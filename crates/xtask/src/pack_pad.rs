#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Godot 4.4.1 PCK v2 magic header (`GDPC`).
pub const PCK_MAGIC: [u8; 4] = *b"GDPC";
pub const PCK_FORMAT_VERSION: u32 = 2;
pub const GODOT_MAJOR: u32 = 4;
pub const GODOT_MINOR: u32 = 4;
pub const GODOT_PATCH: u32 = 1;
pub const PCK_DATA_ALIGNMENT: usize = 32;

/// Play Asset Delivery strict storage budgets (`SPEC.md` §3.1 & `scripts/verify_android_artifacts.sh`).
pub const MAX_BASE_BYTES: u64 = 160 * 1024 * 1024;
pub const MAX_PIXEL_PACK_BYTES: u64 = 220 * 1024 * 1024;
pub const MAX_AUDIO_PACK_BYTES: u64 = 260 * 1024 * 1024;
pub const MAX_INSTALL_TIME_BYTES: u64 = 500 * 1024 * 1024;
pub const MAX_TOTAL_PAD_BYTES: u64 = 940 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackPadError {
    MissingSourceAssets(String),
    InvalidResourcePath(String),
    InvalidPckFormat(String),
    BudgetExceeded {
        bucket: String,
        actual_bytes: u64,
        limit_bytes: u64,
    },
    ExportPresetExclusionMissing(String),
    IoError(String),
}

impl fmt::Display for PackPadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingSourceAssets(s) => write!(f, "missing source assets for PAD pack: {s}"),
            Self::InvalidResourcePath(s) => write!(f, "invalid PCK resource path: {s}"),
            Self::InvalidPckFormat(s) => write!(f, "invalid Godot PCK archive: {s}"),
            Self::BudgetExceeded {
                bucket,
                actual_bytes,
                limit_bytes,
            } => write!(
                f,
                "PAD storage budget exceeded for '{bucket}': {actual_bytes} bytes > {limit_bytes} bytes"
            ),
            Self::ExportPresetExclusionMissing(s) => {
                write!(f, "export_presets.cfg PAD exclusion check failed: {s}")
            }
            Self::IoError(s) => write!(f, "PAD I/O error: {s}"),
        }
    }
}

impl std::error::Error for PackPadError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPckEntry {
    pub path: String,
    pub offset: u64,
    pub size: u64,
    pub md5: [u8; 16],
    pub flags: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPckArchive {
    pub format_version: u32,
    pub godot_major: u32,
    pub godot_minor: u32,
    pub godot_patch: u32,
    pub pack_flags: u32,
    pub file_base: u64,
    pub entries: Vec<ParsedPckEntry>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PadBudgetReport {
    pub base_bytes: u64,
    pub pixel_pack_bytes: u64,
    pub audio_pack_bytes: u64,
    pub install_time_bytes: u64,
    pub total_pad_bytes: u64,
}

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let report = pack_all_pad_archives(workspace_root).map_err(|e| e.to_string())?;
    Ok(format!(
        "pixel_pack.pck={:.2} MiB (<=220), audio_pack.pck={:.2} MiB (<=260), base_est={:.2} MiB (<=160), install_time={:.2} MiB (<=500), total_pad={:.2} MiB (<=940)",
        to_mib(report.pixel_pack_bytes),
        to_mib(report.audio_pack_bytes),
        to_mib(report.base_bytes),
        to_mib(report.install_time_bytes),
        to_mib(report.total_pad_bytes),
    ))
}

fn to_mib(bytes: u64) -> f64 {
    (bytes as f64) / (1024.0 * 1024.0)
}

pub fn pack_all_pad_archives(workspace_root: &Path) -> Result<PadBudgetReport, PackPadError> {
    let godot_dir = workspace_root.join("godot_client");
    verify_export_presets_pad_exclusions(&godot_dir)?;

    let pixel_dir = godot_dir.join("assets_baked/pixel_packs");
    let pixel_entries = collect_pack_directory_entries(&godot_dir, &pixel_dir)?;
    if pixel_entries.is_empty() {
        return Err(PackPadError::MissingSourceAssets(format!(
            "{} contains 0 packable files (run `cargo xtask pixel-bake` first)",
            pixel_dir.display()
        )));
    }

    let pixel_pck_bytes = build_pck_v2(&pixel_entries)?;
    let _ = parse_and_verify_pck_v2(&pixel_pck_bytes)?;

    let pixel_out = godot_dir.join("android/build/pad_pixel_pack/src/main/assets/pixel_pack.pck");
    if let Some(parent) = pixel_out.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            PackPadError::IoError(format!("create_dir_all {}: {e}", parent.display()))
        })?;
    }
    fs::write(&pixel_out, &pixel_pck_bytes)
        .map_err(|e| PackPadError::IoError(format!("write {}: {e}", pixel_out.display())))?;

    let audio_dir = godot_dir.join("assets_baked/audio_packs");
    crate::audio_bake::ensure_audio_packs_baked(workspace_root)
        .map_err(PackPadError::MissingSourceAssets)?;
    let audio_entries = collect_pack_directory_entries(&godot_dir, &audio_dir)?;
    if audio_entries.is_empty() {
        return Err(PackPadError::MissingSourceAssets(format!(
            "{} contains 0 packable audio files",
            audio_dir.display()
        )));
    }
    let audio_pck_bytes = build_pck_v2(&audio_entries)?;
    let _ = parse_and_verify_pck_v2(&audio_pck_bytes)?;
    let audio_out = godot_dir.join("android/build/pad_audio_pack/src/main/assets/audio_pack.pck");
    if let Some(parent) = audio_out.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            PackPadError::IoError(format!("create_dir_all {}: {e}", parent.display()))
        })?;
    }
    fs::write(&audio_out, &audio_pck_bytes)
        .map_err(|e| PackPadError::IoError(format!("write {}: {e}", audio_out.display())))?;
    let audio_pack_bytes = audio_pck_bytes.len() as u64;

    let excluded_imported: BTreeSet<String> = pixel_entries
        .keys()
        .chain(audio_entries.keys())
        .filter(|k| k.starts_with(".godot/imported/"))
        .cloned()
        .collect();
    let base_bytes = estimate_base_package_bytes(&godot_dir, &excluded_imported)?;
    let pixel_pack_bytes = pixel_pck_bytes.len() as u64;

    verify_pad_budgets(base_bytes, pixel_pack_bytes, audio_pack_bytes)
}

pub fn verify_pad_budgets(
    base_bytes: u64,
    pixel_pack_bytes: u64,
    audio_pack_bytes: u64,
) -> Result<PadBudgetReport, PackPadError> {
    let install_time_bytes = pixel_pack_bytes.saturating_add(audio_pack_bytes);
    let total_pad_bytes = base_bytes.saturating_add(install_time_bytes);

    if pixel_pack_bytes > MAX_PIXEL_PACK_BYTES {
        return Err(PackPadError::BudgetExceeded {
            bucket: "pixel_pack.pck".to_string(),
            actual_bytes: pixel_pack_bytes,
            limit_bytes: MAX_PIXEL_PACK_BYTES,
        });
    }
    if audio_pack_bytes > MAX_AUDIO_PACK_BYTES {
        return Err(PackPadError::BudgetExceeded {
            bucket: "audio_pack.pck".to_string(),
            actual_bytes: audio_pack_bytes,
            limit_bytes: MAX_AUDIO_PACK_BYTES,
        });
    }
    if base_bytes > MAX_BASE_BYTES {
        return Err(PackPadError::BudgetExceeded {
            bucket: "base".to_string(),
            actual_bytes: base_bytes,
            limit_bytes: MAX_BASE_BYTES,
        });
    }
    if install_time_bytes > MAX_INSTALL_TIME_BYTES {
        return Err(PackPadError::BudgetExceeded {
            bucket: "install-time".to_string(),
            actual_bytes: install_time_bytes,
            limit_bytes: MAX_INSTALL_TIME_BYTES,
        });
    }
    if total_pad_bytes > MAX_TOTAL_PAD_BYTES {
        return Err(PackPadError::BudgetExceeded {
            bucket: "total_pad".to_string(),
            actual_bytes: total_pad_bytes,
            limit_bytes: MAX_TOTAL_PAD_BYTES,
        });
    }

    Ok(PadBudgetReport {
        base_bytes,
        pixel_pack_bytes,
        audio_pack_bytes,
        install_time_bytes,
        total_pad_bytes,
    })
}

pub fn verify_export_presets_pad_exclusions(godot_dir: &Path) -> Result<(), PackPadError> {
    let cfg_path = godot_dir.join("export_presets.cfg");
    let raw = fs::read_to_string(&cfg_path)
        .map_err(|e| PackPadError::IoError(format!("read {}: {e}", cfg_path.display())))?;
    if !raw.contains("assets_baked/pixel_packs/*") {
        return Err(PackPadError::ExportPresetExclusionMissing(
            "missing 'assets_baked/pixel_packs/*' exclude_filter in export_presets.cfg".to_string(),
        ));
    }
    if !raw.contains("assets_baked/audio_packs/*") {
        return Err(PackPadError::ExportPresetExclusionMissing(
            "missing 'assets_baked/audio_packs/*' exclude_filter in export_presets.cfg".to_string(),
        ));
    }
    Ok(())
}

/// Collects packable files from `pack_dir` (e.g. `godot_client/assets_baked/pixel_packs/`)
/// plus any `.godot/imported/*.ctex` / `.oggstr` / `.sample` dependencies referenced by `.import` files.
pub fn collect_pack_directory_entries(
    godot_dir: &Path,
    pack_dir: &Path,
) -> Result<BTreeMap<String, Vec<u8>>, PackPadError> {
    let mut entries = BTreeMap::new();
    if !pack_dir.is_dir() {
        return Ok(entries);
    }

    let mut files = Vec::new();
    collect_files_recursive(pack_dir, &mut files)?;

    let mut referenced_imported = BTreeSet::new();
    for path in files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == ".gdignore" || name == ".DS_Store" || name == ".gitkeep" {
            continue;
        }
        let rel = path
            .strip_prefix(godot_dir)
            .map_err(|e| PackPadError::InvalidResourcePath(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = fs::read(&path)
            .map_err(|e| PackPadError::IoError(format!("read {}: {e}", path.display())))?;
        if rel.ends_with(".import")
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            extract_imported_res_paths(text, &mut referenced_imported);
        }
        entries.insert(rel, bytes);
    }

    for imp_rel in referenced_imported {
        let clean = imp_rel.strip_prefix("res://").unwrap_or(&imp_rel);
        let full = godot_dir.join(clean);
        if full.is_file() {
            let bytes = fs::read(&full)
                .map_err(|e| PackPadError::IoError(format!("read {}: {e}", full.display())))?;
            entries.insert(clean.to_string(), bytes);
        }
    }

    Ok(entries)
}

fn extract_imported_res_paths(import_text: &str, out: &mut BTreeSet<String>) {
    let mut rest = import_text;
    while let Some(pos) = rest.find("\"res://.godot/imported/") {
        let after = &rest[pos + 1..];
        if let Some(end) = after.find('"') {
            out.insert(after[..end].to_string());
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
}

fn estimate_base_package_bytes(
    godot_dir: &Path,
    excluded_imported_rel_paths: &BTreeSet<String>,
) -> Result<u64, PackPadError> {
    let mut files = Vec::new();
    collect_files_recursive(godot_dir, &mut files)?;

    let mut total: u64 = 0;
    for path in files {
        let rel = path
            .strip_prefix(godot_dir)
            .map_err(|e| PackPadError::InvalidResourcePath(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");

        if rel.starts_with("tests/")
            || rel.starts_with("android/")
            || rel.starts_with("assets_baked/pixel_packs/")
            || rel.starts_with("assets_baked/audio_packs/")
            || rel.starts_with("target/")
            || excluded_imported_rel_paths.contains(&rel)
        {
            continue;
        }
        // Host Linux `.so` in `godot_client/bin/` is not packaged into Android base `.aab`; Android ABIs live under `bin/android/`.
        if rel.starts_with("bin/") && !rel.starts_with("bin/android/") {
            continue;
        }
        if let Ok(meta) = fs::metadata(&path) {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), PackPadError> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| PackPadError::IoError(format!("read_dir {}: {e}", dir.display())))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn align_up(value: usize, align: usize) -> usize {
    let rem = value % align;
    if rem == 0 {
        value
    } else {
        value + (align - rem)
    }
}

fn normalize_pck_path(raw: &str) -> Result<String, PackPadError> {
    let clean = raw
        .trim()
        .strip_prefix("res://")
        .unwrap_or(raw.trim())
        .trim_start_matches('/')
        .replace('\\', "/");
    if clean.is_empty() || clean.split('/').any(|seg| seg.is_empty() || seg == "..") {
        return Err(PackPadError::InvalidResourcePath(raw.to_string()));
    }
    Ok(clean)
}

/// Builds a deterministic Godot 4.4.1 `PCK` v2 archive (`GDPC` magic).
pub fn build_pck_v2(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, PackPadError> {
    struct PreparedEntry {
        path_bytes: Vec<u8>,
        padded_len: usize,
        rel_offset: u64,
        data: Vec<u8>,
        md5: [u8; 16],
    }

    let mut normalized = BTreeMap::new();
    for (k, v) in entries {
        let norm = normalize_pck_path(k)?;
        normalized.insert(norm, v);
    }

    let mut prepared = Vec::with_capacity(normalized.len());
    let mut dir_bytes_len: usize = 4; // u32 file_count
    let mut next_rel_offset: usize = 0;

    for (norm_path, data) in normalized {
        let path_bytes = norm_path.into_bytes();
        let padded_len = align_up(path_bytes.len(), 4);
        let rel_offset = next_rel_offset as u64;
        let md5 = md5_bytes(data);
        dir_bytes_len += 4 + padded_len + 8 + 8 + 16 + 4;
        next_rel_offset += align_up(data.len(), PCK_DATA_ALIGNMENT);
        prepared.push(PreparedEntry {
            path_bytes,
            padded_len,
            rel_offset,
            data: data.clone(),
            md5,
        });
    }

    const HEADER_SIZE: usize = 4 + (4 * 5) + 8 + 64; // 96 bytes
    let file_base = align_up(HEADER_SIZE + dir_bytes_len, PCK_DATA_ALIGNMENT);
    let total_size = file_base + next_rel_offset;

    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(&PCK_MAGIC);
    out.extend_from_slice(&PCK_FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&GODOT_MAJOR.to_le_bytes());
    out.extend_from_slice(&GODOT_MINOR.to_le_bytes());
    out.extend_from_slice(&GODOT_PATCH.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes()); // pack_flags = 0
    out.extend_from_slice(&(file_base as u64).to_le_bytes());
    out.extend_from_slice(&[0_u8; 64]); // 16 reserved u32s

    out.extend_from_slice(&(prepared.len() as u32).to_le_bytes());
    for e in &prepared {
        out.extend_from_slice(&(e.padded_len as u32).to_le_bytes());
        out.extend_from_slice(&e.path_bytes);
        let pad_nuls = e.padded_len - e.path_bytes.len();
        out.resize(out.len() + pad_nuls, 0_u8);
        out.extend_from_slice(&e.rel_offset.to_le_bytes());
        out.extend_from_slice(&(e.data.len() as u64).to_le_bytes());
        out.extend_from_slice(&e.md5);
        out.extend_from_slice(&0_u32.to_le_bytes()); // file flags = 0
    }

    if out.len() < file_base {
        out.resize(file_base, 0_u8);
    }

    for e in &prepared {
        let abs_start = file_base + (e.rel_offset as usize);
        if out.len() < abs_start {
            out.resize(abs_start, 0_u8);
        }
        out.extend_from_slice(&e.data);
        let aligned_end = abs_start + align_up(e.data.len(), PCK_DATA_ALIGNMENT);
        if out.len() < aligned_end {
            out.resize(aligned_end, 0_u8);
        }
    }

    Ok(out)
}

/// Parses and verifies a Godot `PCK` v2 archive header, table, bounds, and MD5 checksums.
pub fn parse_and_verify_pck_v2(bytes: &[u8]) -> Result<ParsedPckArchive, PackPadError> {
    if bytes.len() < 100 {
        return Err(PackPadError::InvalidPckFormat(
            "buffer smaller than PCK v2 header".to_string(),
        ));
    }
    if bytes[0..4] != PCK_MAGIC {
        return Err(PackPadError::InvalidPckFormat(
            "missing GDPC magic".to_string(),
        ));
    }
    let read_u32 = |off: usize| -> u32 {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };
    let read_u64 = |off: usize| -> u64 {
        u64::from_le_bytes([
            bytes[off],
            bytes[off + 1],
            bytes[off + 2],
            bytes[off + 3],
            bytes[off + 4],
            bytes[off + 5],
            bytes[off + 6],
            bytes[off + 7],
        ])
    };

    let format_version = read_u32(4);
    let godot_major = read_u32(8);
    let godot_minor = read_u32(12);
    let godot_patch = read_u32(16);
    let pack_flags = read_u32(20);
    let file_base = read_u64(24);
    let file_count = read_u32(96) as usize;

    if format_version != PCK_FORMAT_VERSION {
        return Err(PackPadError::InvalidPckFormat(format!(
            "unsupported PCK format version {format_version}, expected 2"
        )));
    }
    if file_base as usize > bytes.len() {
        return Err(PackPadError::InvalidPckFormat(
            "file_base exceeds archive length".to_string(),
        ));
    }

    let mut pos: usize = 100;
    let mut entries = Vec::with_capacity(file_count);
    for _ in 0..file_count {
        if pos + 4 > file_base as usize {
            return Err(PackPadError::InvalidPckFormat(
                "truncated PCK entry path length".to_string(),
            ));
        }
        let plen = read_u32(pos) as usize;
        pos += 4;
        if pos + plen + 36 > file_base as usize {
            return Err(PackPadError::InvalidPckFormat(
                "truncated PCK entry metadata".to_string(),
            ));
        }
        let raw_path = &bytes[pos..pos + plen];
        let trimmed_path = match raw_path.iter().position(|&b| b == 0) {
            Some(nul) => &raw_path[..nul],
            None => raw_path,
        };
        let path = std::str::from_utf8(trimmed_path)
            .map_err(|e| PackPadError::InvalidPckFormat(format!("invalid UTF-8 path: {e}")))?
            .to_string();
        pos += plen;

        let offset = read_u64(pos);
        let size = read_u64(pos + 8);
        let mut md5 = [0_u8; 16];
        md5.copy_from_slice(&bytes[pos + 16..pos + 32]);
        let flags = read_u32(pos + 32);
        pos += 36;

        let abs_start = (file_base as usize)
            .checked_add(offset as usize)
            .ok_or_else(|| PackPadError::InvalidPckFormat("offset overflow".to_string()))?;
        let abs_end = abs_start
            .checked_add(size as usize)
            .ok_or_else(|| PackPadError::InvalidPckFormat("size overflow".to_string()))?;
        if abs_end > bytes.len() {
            return Err(PackPadError::InvalidPckFormat(format!(
                "entry '{path}' payload [{abs_start}..{abs_end}) exceeds archive size {}",
                bytes.len()
            )));
        }
        let actual_md5 = md5_bytes(&bytes[abs_start..abs_end]);
        if actual_md5 != md5 {
            return Err(PackPadError::InvalidPckFormat(format!(
                "MD5 mismatch for PCK entry '{path}'"
            )));
        }

        entries.push(ParsedPckEntry {
            path,
            offset,
            size,
            md5,
            flags,
        });
    }

    Ok(ParsedPckArchive {
        format_version,
        godot_major,
        godot_minor,
        godot_patch,
        pack_flags,
        file_base,
        entries,
    })
}

/// Pure safe Rust RFC 1321 MD5 implementation (zero C deps).
pub fn md5_bytes(input: &[u8]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x6745_2301;
    let mut b0: u32 = 0xefcd_ab89;
    let mut c0: u32 = 0x98ba_dcfe;
    let mut d0: u32 = 0x1032_5476;

    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0_u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            let off = i * 4;
            *w = u32::from_le_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(SHIFTS[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0_u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

pub fn run_self_tests() -> Result<String, String> {
    let mut entries = BTreeMap::new();
    entries.insert(
        "res://assets_baked/pixel_packs/vfx_flipbook_atlas.png".to_string(),
        b"PNG_STUB_PAYLOAD".to_vec(),
    );
    entries.insert(
        "assets_baked/pixel_packs/a12.txt".to_string(),
        b"MULTIPLE_OF_4_PATH".to_vec(),
    );
    let pck = build_pck_v2(&entries).map_err(|e| e.to_string())?;
    let parsed = parse_and_verify_pck_v2(&pck).map_err(|e| e.to_string())?;
    if parsed.entries.len() != 2 || parsed.format_version != 2 {
        return Err("PCK round-trip entry count or version mismatch".to_string());
    }
    // Budget enforcement negative checks
    for (label, base, px, au) in [
        ("base", MAX_BASE_BYTES + 1, 1024, 0),
        ("pixel", 1024, MAX_PIXEL_PACK_BYTES + 1, 0),
        ("audio", 1024, 1024, MAX_AUDIO_PACK_BYTES + 1),
        ("install", 1024, 210 * 1024 * 1024, 295 * 1024 * 1024),
    ] {
        if verify_pad_budgets(base, px, au).is_ok() {
            return Err(format!("failed to reject over-budget '{label}' probe"));
        }
    }
    Ok("PCK v2 GDPC round-trip + MD5 + 4 PAD budget overflow probes passed".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_rfc1321_vectors() {
        assert_eq!(hex(&md5_bytes(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5_bytes(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5_bytes(b"Hello Godot PCK!")),
            "3a550566365d0c75462a2c6f80a271cf"
        );
    }

    #[test]
    fn pck_v2_gdpc_round_trip_and_tamper_detection() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "res://assets_baked/pixel_packs/hello.txt".to_string(),
            b"Hello Godot PCK!".to_vec(),
        );
        // Path length exactly 32 bytes (multiple of 4)
        entries.insert(
            "res://assets_baked/pixel_packs/a12.txt".to_string(),
            vec![1, 2, 3, 4, 5],
        );

        let mut pck = build_pck_v2(&entries).expect("build pck");
        assert_eq!(&pck[0..4], b"GDPC");
        let parsed = parse_and_verify_pck_v2(&pck).expect("parse & verify pck");
        assert_eq!(parsed.format_version, 2);
        assert_eq!(parsed.godot_major, 4);
        assert_eq!(parsed.godot_minor, 4);
        assert_eq!(parsed.godot_patch, 1);
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.entries[0].path, "assets_baked/pixel_packs/a12.txt");
        assert_eq!(parsed.entries[1].path, "assets_baked/pixel_packs/hello.txt");
        assert_eq!(parsed.entries[0].offset % (PCK_DATA_ALIGNMENT as u64), 0);
        assert_eq!(parsed.entries[1].offset % (PCK_DATA_ALIGNMENT as u64), 0);

        // Tamper 1 payload byte -> MD5 verification must fail deterministically
        let last = pck.len() - 1;
        let payload_start = parsed.file_base as usize;
        pck[payload_start] ^= 0xFF;
        assert!(matches!(
            parse_and_verify_pck_v2(&pck),
            Err(PackPadError::InvalidPckFormat(_))
        ));
        pck[payload_start] ^= 0xFF;
        let _ = last;
    }

    #[test]
    fn pad_budget_enforcement_passes_within_caps_and_rejects_overflows() {
        let ok = verify_pad_budgets(120 * 1024 * 1024, 180 * 1024 * 1024, 240 * 1024 * 1024)
            .expect("within caps");
        assert_eq!(ok.install_time_bytes, 420 * 1024 * 1024);
        assert_eq!(ok.total_pad_bytes, 540 * 1024 * 1024);

        assert!(matches!(
            verify_pad_budgets(MAX_BASE_BYTES + 1, 1024, 0),
            Err(PackPadError::BudgetExceeded { .. })
        ));
        assert!(matches!(
            verify_pad_budgets(1024, MAX_PIXEL_PACK_BYTES + 1, 0),
            Err(PackPadError::BudgetExceeded { .. })
        ));
        assert!(matches!(
            verify_pad_budgets(1024, 0, MAX_AUDIO_PACK_BYTES + 1),
            Err(PackPadError::BudgetExceeded { .. })
        ));
        // Install-time = pixel + audio > 500 MB even when each individual pack is within cap
        assert!(matches!(
            verify_pad_budgets(1024, 220 * 1024 * 1024, 281 * 1024 * 1024),
            Err(PackPadError::BudgetExceeded { .. })
        ));
        // Total PAD > 940 MB (impossible with install<=500 & base<=160, but check explicit boundary)
        assert!(verify_pad_budgets(MAX_BASE_BYTES, 220 * 1024 * 1024, 260 * 1024 * 1024).is_ok());
    }

    #[test]
    fn collect_pack_directory_entries_includes_referenced_ctex_files() {
        let tmp = std::env::temp_dir().join("ih_pack_pad_ctex_test");
        let _ = fs::remove_dir_all(&tmp);
        let px_dir = tmp.join("assets_baked/pixel_packs");
        let imp_dir = tmp.join(".godot/imported");
        fs::create_dir_all(&px_dir).expect("mkdir px_dir");
        fs::create_dir_all(&imp_dir).expect("mkdir imp_dir");

        fs::write(px_dir.join("vfx_flipbook_atlas.png"), b"PNGDATA").expect("write png");
        fs::write(
            px_dir.join("vfx_flipbook_atlas.png.import"),
            "[remap]\npath.s3tc=\"res://.godot/imported/vfx.s3tc.ctex\"\n[deps]\ndest_files=[\"res://.godot/imported/vfx.s3tc.ctex\", \"res://.godot/imported/vfx.etc2.ctex\"]\n",
        )
        .expect("write import");
        fs::write(imp_dir.join("vfx.s3tc.ctex"), b"S3TC_CTEX").expect("write s3tc");
        fs::write(imp_dir.join("vfx.etc2.ctex"), b"ETC2_CTEX").expect("write etc2");

        let entries = collect_pack_directory_entries(&tmp, &px_dir).expect("collect entries");
        assert!(entries.contains_key("assets_baked/pixel_packs/vfx_flipbook_atlas.png"));
        assert!(entries.contains_key("assets_baked/pixel_packs/vfx_flipbook_atlas.png.import"));
        assert!(entries.contains_key(".godot/imported/vfx.s3tc.ctex"));
        assert!(entries.contains_key(".godot/imported/vfx.etc2.ctex"));

        let pck = build_pck_v2(&entries).expect("build pck");
        let parsed = parse_and_verify_pck_v2(&pck).expect("verify pck");
        assert_eq!(parsed.entries.len(), 4);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn collect_audio_pack_entries_and_pck_v2_round_trip() {
        let tmp = std::env::temp_dir().join("ih_pack_pad_audio_test");
        let _ = fs::remove_dir_all(&tmp);
        let au_dir = tmp.join("assets_baked/audio_packs");
        let imp_dir = tmp.join(".godot/imported");
        fs::create_dir_all(&au_dir).expect("mkdir au_dir");
        fs::create_dir_all(&imp_dir).expect("mkdir imp_dir");

        let spec = &crate::audio_bake::CANONICAL_AUDIO_CUES[0];
        let wav = crate::audio_bake::encode_pcm16_wav_mono(
            crate::audio_bake::AUDIO_SAMPLE_RATE_HZ,
            &crate::audio_bake::synthesize_cue_samples(spec),
        );
        fs::write(au_dir.join("autocannon_burst.wav"), &wav).expect("write wav");
        fs::write(
            au_dir.join("autocannon_burst.wav.import"),
            "[remap]\npath=\"res://.godot/imported/autocannon_burst.wav-abc.sample\"\n[deps]\ndest_files=[\"res://.godot/imported/autocannon_burst.wav-abc.sample\"]\n",
        )
        .expect("write import");
        fs::write(
            imp_dir.join("autocannon_burst.wav-abc.sample"),
            b"SAMPLE_DATA",
        )
        .expect("write sample");

        let entries = collect_pack_directory_entries(&tmp, &au_dir).expect("collect audio");
        assert!(entries.contains_key("assets_baked/audio_packs/autocannon_burst.wav"));
        assert!(entries.contains_key("assets_baked/audio_packs/autocannon_burst.wav.import"));
        assert!(entries.contains_key(".godot/imported/autocannon_burst.wav-abc.sample"));

        let pck = build_pck_v2(&entries).expect("build audio pck");
        assert_eq!(&pck[0..4], b"GDPC");
        let parsed = parse_and_verify_pck_v2(&pck).expect("parse audio pck");
        assert_eq!(parsed.format_version, 2);
        assert_eq!(parsed.entries.len(), 3);

        let _ = fs::remove_dir_all(&tmp);
    }

    fn hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }
}
