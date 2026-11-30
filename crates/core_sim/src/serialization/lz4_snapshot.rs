use crate::serialization::codec::{
    CodecError, lz4_compress_block_into, lz4_decompress_block_into,
    lz4_max_compressed_bytes_for_slice, xxh64_canonical,
};

pub const LZ4_SNAPSHOT_MAGIC: [u8; 4] = *b"IHSN";
pub const LZ4_SNAPSHOT_VERSION: u16 = 1;
pub const LZ4_SNAPSHOT_HEADER_BYTES: u32 = 32;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SnapshotError {
    BufferOverflow,
    UnexpectedEof,
    BadMagic,
    UnsupportedVersion { found: u16 },
    InvalidData,
    ChecksumMismatch { expected: u64, actual: u64 },
    Codec(CodecError),
}

/// 32-byte zero-padding Little-Endian framing header preceding the LZ4-compressed snapshot payload.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Lz4SnapshotHeader {
    pub magic: [u8; 4],
    pub schema_version: u16,
    pub flags: u16,
    pub tick: u32,
    pub uncompressed_len: u32,
    pub compressed_len: u32,
    pub reserved: u32,
    pub payload_xxh64: u64,
}
const _: () = assert!(core::mem::size_of::<Lz4SnapshotHeader>() == 32);

impl Lz4SnapshotHeader {
    pub fn to_le_bytes(self) -> [u8; 32] {
        let mut out = [0_u8; 32];
        out[0..4].copy_from_slice(&self.magic);
        out[4..6].copy_from_slice(&self.schema_version.to_le_bytes());
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.tick.to_le_bytes());
        out[12..16].copy_from_slice(&self.uncompressed_len.to_le_bytes());
        out[16..20].copy_from_slice(&self.compressed_len.to_le_bytes());
        out[20..24].copy_from_slice(&self.reserved.to_le_bytes());
        out[24..32].copy_from_slice(&self.payload_xxh64.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8]) -> Result<Self, SnapshotError> {
        let buf_len = buf.len() as u32;
        if buf_len < LZ4_SNAPSHOT_HEADER_BYTES {
            return Err(SnapshotError::UnexpectedEof);
        }
        let magic = [buf[0], buf[1], buf[2], buf[3]];
        if magic != LZ4_SNAPSHOT_MAGIC {
            return Err(SnapshotError::BadMagic);
        }
        let schema_version = u16::from_le_bytes([buf[4], buf[5]]);
        if schema_version != LZ4_SNAPSHOT_VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                found: schema_version,
            });
        }
        Ok(Self {
            magic,
            schema_version,
            flags: u16::from_le_bytes([buf[6], buf[7]]),
            tick: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
            uncompressed_len: u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]),
            compressed_len: u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]),
            reserved: u32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
            payload_xxh64: u64::from_le_bytes([
                buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
            ]),
        })
    }
}

/// Zero-allocation Little-Endian binary writer into a caller-supplied mutable byte slice.
pub struct SnapshotWriter<'a> {
    buf: &'a mut [u8],
    pos: u32,
}

impl<'a> SnapshotWriter<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub const fn position(&self) -> u32 {
        self.pos
    }

    pub fn written_slice(&self) -> &[u8] {
        &self.buf[0..self.pos as usize]
    }

    pub fn write_bytes(&mut self, src: &[u8]) -> Result<(), SnapshotError> {
        let src_len = src.len() as u32;
        let cap = self.buf.len() as u32;
        let end = self
            .pos
            .checked_add(src_len)
            .ok_or(SnapshotError::BufferOverflow)?;
        if end > cap {
            return Err(SnapshotError::BufferOverflow);
        }
        self.buf[self.pos as usize..end as usize].copy_from_slice(src);
        self.pos = end;
        Ok(())
    }

    pub fn write_u8(&mut self, v: u8) -> Result<(), SnapshotError> {
        self.write_bytes(&[v])
    }

    pub fn write_bool(&mut self, v: bool) -> Result<(), SnapshotError> {
        self.write_u8(u8::from(v))
    }

    pub fn write_u16_le(&mut self, v: u16) -> Result<(), SnapshotError> {
        self.write_bytes(&v.to_le_bytes())
    }

    pub fn write_i16_le(&mut self, v: i16) -> Result<(), SnapshotError> {
        self.write_bytes(&v.to_le_bytes())
    }

    pub fn write_u32_le(&mut self, v: u32) -> Result<(), SnapshotError> {
        self.write_bytes(&v.to_le_bytes())
    }

    pub fn write_i32_le(&mut self, v: i32) -> Result<(), SnapshotError> {
        self.write_bytes(&v.to_le_bytes())
    }

    pub fn write_u64_le(&mut self, v: u64) -> Result<(), SnapshotError> {
        self.write_bytes(&v.to_le_bytes())
    }

    pub fn write_i64_le(&mut self, v: i64) -> Result<(), SnapshotError> {
        self.write_bytes(&v.to_le_bytes())
    }
}

/// Zero-allocation Little-Endian binary reader over an uncompressed snapshot byte slice.
pub struct SnapshotReader<'a> {
    buf: &'a [u8],
    pos: u32,
}

impl<'a> SnapshotReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub const fn position(&self) -> u32 {
        self.pos
    }

    pub fn remaining(&self) -> u32 {
        (self.buf.len() as u32).saturating_sub(self.pos)
    }

    pub fn read_exact(&mut self, len: u32) -> Result<&'a [u8], SnapshotError> {
        let cap = self.buf.len() as u32;
        let end = self
            .pos
            .checked_add(len)
            .ok_or(SnapshotError::UnexpectedEof)?;
        if end > cap {
            return Err(SnapshotError::UnexpectedEof);
        }
        let out = &self.buf[self.pos as usize..end as usize];
        self.pos = end;
        Ok(out)
    }

    pub fn read_u8(&mut self) -> Result<u8, SnapshotError> {
        Ok(self.read_exact(1)?[0])
    }

    pub fn read_bool(&mut self) -> Result<bool, SnapshotError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(SnapshotError::InvalidData),
        }
    }

    pub fn read_u16_le(&mut self) -> Result<u16, SnapshotError> {
        let b = self.read_exact(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn read_i16_le(&mut self) -> Result<i16, SnapshotError> {
        let b = self.read_exact(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    pub fn read_u32_le(&mut self) -> Result<u32, SnapshotError> {
        let b = self.read_exact(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_i32_le(&mut self) -> Result<i32, SnapshotError> {
        let b = self.read_exact(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_u64_le(&mut self) -> Result<u64, SnapshotError> {
        let b = self.read_exact(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    pub fn read_i64_le(&mut self) -> Result<i64, SnapshotError> {
        let b = self.read_exact(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

/// Compresses `raw_payload` into `dst` with a 28-byte `Lz4SnapshotHeader` (`0` heap allocations).
pub fn pack_lz4_snapshot_into(
    tick: u32,
    flags: u16,
    raw_payload: &[u8],
    dst: &mut [u8],
) -> Result<u32, SnapshotError> {
    let dst_len = dst.len() as u32;
    if dst_len < LZ4_SNAPSHOT_HEADER_BYTES {
        return Err(SnapshotError::BufferOverflow);
    }
    let _max_comp =
        lz4_max_compressed_bytes_for_slice(raw_payload).map_err(SnapshotError::Codec)?;
    let comp_len =
        lz4_compress_block_into(raw_payload, &mut dst[LZ4_SNAPSHOT_HEADER_BYTES as usize..])
            .map_err(SnapshotError::Codec)?;
    let payload_xxh64 = xxh64_canonical(raw_payload);
    let hdr = Lz4SnapshotHeader {
        magic: LZ4_SNAPSHOT_MAGIC,
        schema_version: LZ4_SNAPSHOT_VERSION,
        flags,
        tick,
        uncompressed_len: raw_payload.len() as u32,
        compressed_len: comp_len,
        reserved: 0,
        payload_xxh64,
    };
    dst[0..LZ4_SNAPSHOT_HEADER_BYTES as usize].copy_from_slice(&hdr.to_le_bytes());
    LZ4_SNAPSHOT_HEADER_BYTES
        .checked_add(comp_len)
        .ok_or(SnapshotError::BufferOverflow)
}

/// Validates and decompresses an `Lz4Snapshot` frame into `raw_out` (`0` heap allocations).
pub fn unpack_lz4_snapshot_into(
    src: &[u8],
    raw_out: &mut [u8],
) -> Result<Lz4SnapshotHeader, SnapshotError> {
    let hdr = Lz4SnapshotHeader::from_le_bytes(src)?;
    let total_src_needed = LZ4_SNAPSHOT_HEADER_BYTES
        .checked_add(hdr.compressed_len)
        .ok_or(SnapshotError::UnexpectedEof)?;
    if (src.len() as u32) < total_src_needed {
        return Err(SnapshotError::UnexpectedEof);
    }
    if (raw_out.len() as u32) < hdr.uncompressed_len {
        return Err(SnapshotError::BufferOverflow);
    }
    let comp_slice = &src[LZ4_SNAPSHOT_HEADER_BYTES as usize..total_src_needed as usize];
    let out_slice = &mut raw_out[0..hdr.uncompressed_len as usize];
    let dec_len = lz4_decompress_block_into(comp_slice, out_slice).map_err(SnapshotError::Codec)?;
    if dec_len != hdr.uncompressed_len {
        return Err(SnapshotError::Codec(
            CodecError::DecompressedLengthMismatch {
                expected: hdr.uncompressed_len,
                actual: dec_len,
            },
        ));
    }
    let actual_xxh64 = xxh64_canonical(out_slice);
    if actual_xxh64 != hdr.payload_xxh64 {
        return Err(SnapshotError::ChecksumMismatch {
            expected: hdr.payload_xxh64,
            actual: actual_xxh64,
        });
    }
    Ok(hdr)
}
