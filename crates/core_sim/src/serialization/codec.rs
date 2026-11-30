use lz4_flex::block::{compress_into, decompress_into, get_maximum_output_size};
use xxhash_rust::xxh64::{Xxh64, xxh64};

pub const CANONICAL_XXH64_SEED: u64 = 0x4952_4F4E_485A_3432; // "IRONHZ42"
pub const MAX_LZ4_SNAPSHOT_UNCOMPRESSED_BYTES: u32 = 16 * 1024 * 1024;
pub const LZ4_FRAME_LEN_HEADER_BYTES: u32 = 4;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CodecError {
    InputTooLarge { byte_len: u64 },
    OutputBufferTooSmall,
    TruncatedFramedHeader,
    DecompressFailed,
    DecompressedLengthMismatch { expected: u32, actual: u32 },
}

pub fn lz4_max_compressed_bytes_for_slice(src: &[u8]) -> Result<u32, CodecError> {
    let src_len_u64 = src.len() as u64;
    if src_len_u64 > (MAX_LZ4_SNAPSHOT_UNCOMPRESSED_BYTES as u64) {
        return Err(CodecError::InputTooLarge {
            byte_len: src_len_u64,
        });
    }
    u32::try_from(get_maximum_output_size(src.len())).map_err(|_| CodecError::OutputBufferTooSmall)
}

pub fn lz4_compress_block_into(src: &[u8], dst: &mut [u8]) -> Result<u32, CodecError> {
    let _max_needed = lz4_max_compressed_bytes_for_slice(src)?;
    let written = compress_into(src, dst).map_err(|_| CodecError::OutputBufferTooSmall)?;
    u32::try_from(written).map_err(|_| CodecError::OutputBufferTooSmall)
}

pub fn lz4_decompress_block_into(src: &[u8], dst: &mut [u8]) -> Result<u32, CodecError> {
    let written = decompress_into(src, dst).map_err(|_| CodecError::DecompressFailed)?;
    u32::try_from(written).map_err(|_| CodecError::DecompressFailed)
}

/// Writes a 4-byte Little-Endian `uncompressed_len: u32` header followed by a raw LZ4 block
/// with `0` heap allocations.
pub fn lz4_compress_framed_into(src: &[u8], dst: &mut [u8]) -> Result<u32, CodecError> {
    let src_len_u64 = src.len() as u64;
    if src_len_u64 > (MAX_LZ4_SNAPSHOT_UNCOMPRESSED_BYTES as u64) {
        return Err(CodecError::InputTooLarge {
            byte_len: src_len_u64,
        });
    }
    if (dst.len() as u64) < (LZ4_FRAME_LEN_HEADER_BYTES as u64) {
        return Err(CodecError::OutputBufferTooSmall);
    }
    let uncompressed_len = src.len() as u32;
    dst[0..4].copy_from_slice(&uncompressed_len.to_le_bytes());

    let compressed_len = lz4_compress_block_into(src, &mut dst[4..])?;
    compressed_len
        .checked_add(LZ4_FRAME_LEN_HEADER_BYTES)
        .ok_or(CodecError::OutputBufferTooSmall)
}

/// Reads a 4-byte Little-Endian `uncompressed_len: u32` header and decompresses the LZ4 block
/// into `dst` with `0` heap allocations.
pub fn lz4_decompress_framed_into(src: &[u8], dst: &mut [u8]) -> Result<u32, CodecError> {
    if (src.len() as u64) < (LZ4_FRAME_LEN_HEADER_BYTES as u64) {
        return Err(CodecError::TruncatedFramedHeader);
    }
    let expected_len = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
    if expected_len > MAX_LZ4_SNAPSHOT_UNCOMPRESSED_BYTES {
        return Err(CodecError::InputTooLarge {
            byte_len: expected_len as u64,
        });
    }
    if (dst.len() as u64) < (expected_len as u64) {
        return Err(CodecError::OutputBufferTooSmall);
    }
    let actual_len = lz4_decompress_block_into(&src[4..], &mut dst[0..expected_len as usize])?;
    if actual_len != expected_len {
        return Err(CodecError::DecompressedLengthMismatch {
            expected: expected_len,
            actual: actual_len,
        });
    }
    Ok(actual_len)
}

pub fn xxh64_checksum(bytes: &[u8], seed: u64) -> u64 {
    xxh64(bytes, seed)
}

pub fn xxh64_canonical(bytes: &[u8]) -> u64 {
    xxh64(bytes, CANONICAL_XXH64_SEED)
}

pub struct DeterministicXxh64 {
    inner: Xxh64,
}

impl DeterministicXxh64 {
    pub const fn new(seed: u64) -> Self {
        Self {
            inner: Xxh64::new(seed),
        }
    }

    pub const fn canonical() -> Self {
        Self::new(CANONICAL_XXH64_SEED)
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    pub fn write_u8(&mut self, v: u8) {
        self.inner.update(&[v]);
    }

    pub fn write_u16_le(&mut self, v: u16) {
        self.inner.update(&v.to_le_bytes());
    }

    pub fn write_i16_le(&mut self, v: i16) {
        self.inner.update(&v.to_le_bytes());
    }

    pub fn write_u32_le(&mut self, v: u32) {
        self.inner.update(&v.to_le_bytes());
    }

    pub fn write_i32_le(&mut self, v: i32) {
        self.inner.update(&v.to_le_bytes());
    }

    pub fn write_u64_le(&mut self, v: u64) {
        self.inner.update(&v.to_le_bytes());
    }

    pub fn write_i64_le(&mut self, v: i64) {
        self.inner.update(&v.to_le_bytes());
    }

    pub fn finish(&self) -> u64 {
        self.inner.digest()
    }
}
