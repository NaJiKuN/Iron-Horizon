use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use core_sim::data::faction_registry::FactionRegistry;
use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use core_sim::maps::OfficialMapData;
use core_sim::scenario::ScenarioDefinition;

const FORBIDDEN_NATIVE_C_CRATES: &[&str] = &[
    "cc",
    "cmake",
    "openssl",
    "openssl-sys",
    "ring",
    "aws-lc-sys",
    "aws-lc-rs",
    "libsqlite3-sys",
    "zstd-sys",
    "bzip2-sys",
    "curl-sys",
    "freetype-sys",
];

const OS_SYSCALL_CRATES_FORBIDDEN_IN_NO_STD: &[&str] = &[
    "libc",
    "linux-raw-sys",
    "windows-sys",
    "windows-targets",
    "wasi",
];

const BINARY_SKIP_EXTENSIONS: &[&str] = &[
    "png", "vox", "pck", "ogg", "wav", "opus", "ktx2", "ctex", "spv", "ttf", "otf", "woff",
    "woff2", "so", "dll", "dylib", "rlib", "rmeta", "apk", "aab", "apks", "aar", "keystore",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchViolationKind {
    WireProtocolNonZeroDeps,
    CoreSimForbiddenDep,
    Lz4FlexAllocOrStdFeatureLeak,
    NoStdCrateTransitiveOsDep,
    ServerDependsOnGodotBridge,
    ForbiddenDefaultFeature,
    ForbiddenNativeOrCCrate,
    ForbiddenShaderInstanceColor,
    ForbiddenPatternImmediateMesh,
    ForbiddenPatternPixelfxOrFont,
    ForbiddenPatternUniversalLpcOrCopyleft,
    ForbiddenPatternRgba16UiOrVat,
    ForbiddenMidMatchMultiMeshAlloc,
    ExcessAllowUnsafeInBridge,
    ForbiddenSubstituteAndroidApp,
    DataJsonParseOrIdMismatch,
}

#[derive(Clone, Debug)]
pub struct ArchViolation {
    pub kind: ArchViolationKind,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct ResolvedNode {
    pub features: BTreeSet<String>,
    pub normal_or_build_deps: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CrateManifestSummary {
    pub name: String,
    pub runtime_and_build_deps: BTreeSet<String>,
    pub default_features: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct VirtualFile {
    pub rel_path: String,
    pub text_content: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ArchitectureSnapshot {
    pub manifests: BTreeMap<String, CrateManifestSummary>,
    pub lock_packages: BTreeSet<String>,
    pub resolved_nodes: BTreeMap<String, ResolvedNode>,
    pub scanned_files: Vec<VirtualFile>,
    pub data_json_files: BTreeMap<String, String>,
}

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let started = Instant::now();
    let snapshot = load_workspace_snapshot(workspace_root)?;
    let violations = validate_architecture_snapshot(&snapshot);
    if !violations.is_empty() {
        let mut msg = String::new();
        for v in &violations {
            msg.push_str(&format!("  - [{:?}] {}\n", v.kind, v.detail));
        }
        return Err(msg);
    }

    let elapsed = started.elapsed();
    if elapsed.as_secs_f64() >= 1.0 {
        return Err(format!(
            "check-architecture exceeded < 1.0s budget: {:.3}s",
            elapsed.as_secs_f64()
        ));
    }

    Ok(format!(
        "verified {} workspace crates, {} lock packages, {} scanned files, {} data JSONs in {:.1}ms",
        snapshot.manifests.len(),
        snapshot.lock_packages.len(),
        snapshot.scanned_files.len(),
        snapshot.data_json_files.len(),
        elapsed.as_secs_f64() * 1000.0
    ))
}

fn load_workspace_snapshot(root: &Path) -> Result<ArchitectureSnapshot, String> {
    let mut snap = ArchitectureSnapshot::default();

    // 1. Parse crate Cargo.toml files under crates/*
    let crates_dir = root.join("crates");
    if crates_dir.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(&crates_dir)
            .map_err(|e| format!("failed to read crates/: {e}"))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let cargo_toml = entry.path().join("Cargo.toml");
            if cargo_toml.is_file() {
                let raw = fs::read_to_string(&cargo_toml)
                    .map_err(|e| format!("failed to read {}: {e}", cargo_toml.display()))?;
                let summary = parse_crate_cargo_toml(&raw, &cargo_toml)?;
                snap.manifests.insert(summary.name.clone(), summary);
            }
        }
    }

    // 2. Parse Cargo.lock package names
    let lock_path = root.join("Cargo.lock");
    if !lock_path.is_file() {
        return Err("Cargo.lock is missing at workspace root (must be committed)".to_string());
    }
    let lock_raw =
        fs::read_to_string(&lock_path).map_err(|e| format!("failed to read Cargo.lock: {e}"))?;
    snap.lock_packages = parse_cargo_lock_packages(&lock_raw);

    // 3. Parse offline resolved Cargo feature graph via `cargo metadata --format-version 1 --offline`
    snap.resolved_nodes = load_offline_cargo_resolve(root)?;

    // 4. Scan godot_client/, assets_raw/, tools/, crates/sim_bridge_gdext/, and substitute Android dirs
    for scan_dir in [
        "godot_client",
        "assets_raw",
        "tools",
        "crates/sim_bridge_gdext",
        "app",
    ] {
        let full = root.join(scan_dir);
        if full.exists() {
            collect_scanned_files(root, &full, &mut snap.scanned_files)?;
        }
    }

    // 5. Load milestone-present data/*.json files
    let data_dir = root.join("data");
    if data_dir.is_dir() {
        collect_data_json_files(root, &data_dir, &mut snap.data_json_files)?;
    }

    Ok(snap)
}

fn parse_crate_cargo_toml(raw: &str, path: &Path) -> Result<CrateManifestSummary, String> {
    let mut summary = CrateManifestSummary::default();
    let mut section = String::new();

    for raw_line in raw.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }

        if section == "package"
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "name"
        {
            summary.name = unquote_toml_str(v.trim());
        } else if (section == "dependencies"
            || section == "build-dependencies"
            || section.ends_with(".dependencies")
            || section.ends_with(".build-dependencies"))
            && !section.contains("dev-dependencies")
            && let Some((k, _)) = line.split_once('=')
        {
            let dep_key = k.trim().trim_matches('"');
            if !dep_key.is_empty() {
                summary.runtime_and_build_deps.insert(dep_key.to_string());
            }
        } else if section == "features"
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "default"
        {
            for item in extract_quoted_array_strings(v.trim()) {
                summary.default_features.insert(item);
            }
        }
    }

    if summary.name.is_empty() {
        return Err(format!("missing [package] name in {}", path.display()));
    }
    Ok(summary)
}

fn unquote_toml_str(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn extract_quoted_array_strings(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            if i <= bytes.len()
                && let Ok(s) = std::str::from_utf8(&bytes[start..i])
            {
                out.push(s.to_string());
            }
        }
        i += 1;
    }
    out
}

fn parse_cargo_lock_packages(lock_raw: &str) -> BTreeSet<String> {
    let mut pkgs = BTreeSet::new();
    let mut in_pkg = false;
    for raw_line in lock_raw.lines() {
        let line = raw_line.trim();
        if line == "[[package]]" {
            in_pkg = true;
            continue;
        }
        if line.starts_with('[') {
            in_pkg = false;
            continue;
        }
        if in_pkg
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "name"
        {
            pkgs.insert(unquote_toml_str(v));
        }
    }
    pkgs
}

fn load_offline_cargo_resolve(root: &Path) -> Result<BTreeMap<String, ResolvedNode>, String> {
    let cargo_bin = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(cargo_bin)
        .args(["metadata", "--format-version", "1", "--offline"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("failed to run cargo metadata --offline: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("cargo metadata --offline failed: {stderr}"));
    }

    let stdout = String::from_utf8(output.stdout)
        .map_err(|e| format!("invalid UTF-8 in cargo metadata output: {e}"))?;
    parse_cargo_metadata_resolve(&stdout)
}

#[derive(Clone, Debug)]
enum MetaJson {
    Null,
    Bool,
    Num,
    Str(String),
    Arr(Vec<MetaJson>),
    Obj(BTreeMap<String, MetaJson>),
}

impl MetaJson {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[MetaJson]> {
        match self {
            Self::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    fn as_obj(&self) -> Option<&BTreeMap<String, MetaJson>> {
        match self {
            Self::Obj(o) => Some(o),
            _ => None,
        }
    }
}

struct PermissiveJsonParser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> PermissiveJsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self) -> Result<MetaJson, String> {
        self.skip_ws();
        if self.pos >= self.b.len() {
            return Err("unexpected EOF in cargo metadata JSON".to_string());
        }
        match self.b[self.pos] {
            b'"' => self.parse_str().map(MetaJson::Str),
            b'{' => {
                self.pos += 1;
                self.skip_ws();
                let mut map = BTreeMap::new();
                if self.pos < self.b.len() && self.b[self.pos] == b'}' {
                    self.pos += 1;
                    return Ok(MetaJson::Obj(map));
                }
                loop {
                    self.skip_ws();
                    let k = self.parse_str()?;
                    self.skip_ws();
                    if self.pos >= self.b.len() || self.b[self.pos] != b':' {
                        return Err("expected ':' in cargo metadata JSON".to_string());
                    }
                    self.pos += 1;
                    let v = self.parse_val()?;
                    map.insert(k, v);
                    self.skip_ws();
                    if self.pos < self.b.len() && self.b[self.pos] == b',' {
                        self.pos += 1;
                    } else if self.pos < self.b.len() && self.b[self.pos] == b'}' {
                        self.pos += 1;
                        return Ok(MetaJson::Obj(map));
                    } else {
                        return Err("expected ',' or '}' in cargo metadata JSON".to_string());
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                self.skip_ws();
                let mut items = Vec::new();
                if self.pos < self.b.len() && self.b[self.pos] == b']' {
                    self.pos += 1;
                    return Ok(MetaJson::Arr(items));
                }
                loop {
                    items.push(self.parse_val()?);
                    self.skip_ws();
                    if self.pos < self.b.len() && self.b[self.pos] == b',' {
                        self.pos += 1;
                    } else if self.pos < self.b.len() && self.b[self.pos] == b']' {
                        self.pos += 1;
                        return Ok(MetaJson::Arr(items));
                    } else {
                        return Err("expected ',' or ']' in cargo metadata JSON".to_string());
                    }
                }
            }
            b't' => {
                self.pos += 4;
                Ok(MetaJson::Bool)
            }
            b'f' => {
                self.pos += 5;
                Ok(MetaJson::Bool)
            }
            b'n' => {
                self.pos += 4;
                Ok(MetaJson::Null)
            }
            _ => {
                while self.pos < self.b.len()
                    && !matches!(
                        self.b[self.pos],
                        b',' | b']' | b'}' | b' ' | b'\t' | b'\r' | b'\n'
                    )
                {
                    self.pos += 1;
                }
                Ok(MetaJson::Num)
            }
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.pos >= self.b.len() || self.b[self.pos] != b'"' {
            return Err("expected '\"'".to_string());
        }
        self.pos += 1;
        let mut out = Vec::new();
        while self.pos < self.b.len() {
            let c = self.b[self.pos];
            self.pos += 1;
            if c == b'"' {
                return String::from_utf8(out).map_err(|e| e.to_string());
            }
            if c == b'\\' && self.pos < self.b.len() {
                let esc = self.b[self.pos];
                self.pos += 1;
                match esc {
                    b'"' | b'\\' | b'/' => out.push(esc),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'u' => {
                        if self.pos + 4 <= self.b.len() {
                            self.pos += 4;
                        }
                        out.push(b'?');
                    }
                    _ => out.push(esc),
                }
            } else {
                out.push(c);
            }
        }
        Err("unterminated string in cargo metadata".to_string())
    }
}

fn parse_cargo_metadata_resolve(json_str: &str) -> Result<BTreeMap<String, ResolvedNode>, String> {
    let mut p = PermissiveJsonParser {
        b: json_str.as_bytes(),
        pos: 0,
    };
    let root = p.parse_val()?;
    let root_obj = root
        .as_obj()
        .ok_or_else(|| "cargo metadata root is not an object".to_string())?;

    let mut id_to_name: BTreeMap<String, String> = BTreeMap::new();
    if let Some(packages) = root_obj.get("packages").and_then(MetaJson::as_arr) {
        for pkg in packages {
            if let Some(obj) = pkg.as_obj()
                && let (Some(id), Some(name)) = (
                    obj.get("id").and_then(MetaJson::as_str),
                    obj.get("name").and_then(MetaJson::as_str),
                )
            {
                id_to_name.insert(id.to_string(), name.to_string());
            }
        }
    }

    let mut nodes_by_name: BTreeMap<String, ResolvedNode> = BTreeMap::new();
    let resolve_nodes = root_obj
        .get("resolve")
        .and_then(MetaJson::as_obj)
        .and_then(|r| r.get("nodes"))
        .and_then(MetaJson::as_arr)
        .ok_or_else(|| "cargo metadata missing resolve.nodes".to_string())?;

    for node in resolve_nodes {
        let Some(obj) = node.as_obj() else {
            continue;
        };
        let Some(pkg_id) = obj.get("id").and_then(MetaJson::as_str) else {
            continue;
        };
        let pkg_name = id_to_name
            .get(pkg_id)
            .cloned()
            .unwrap_or_else(|| pkg_id.to_string());

        let entry = nodes_by_name.entry(pkg_name).or_default();

        if let Some(feats) = obj.get("features").and_then(MetaJson::as_arr) {
            for f in feats {
                if let Some(fs_str) = f.as_str() {
                    entry.features.insert(fs_str.to_string());
                }
            }
        }

        if let Some(deps) = obj.get("deps").and_then(MetaJson::as_arr) {
            for dep in deps {
                let Some(dep_obj) = dep.as_obj() else {
                    continue;
                };
                let Some(dep_pkg_id) = dep_obj.get("pkg").and_then(MetaJson::as_str) else {
                    continue;
                };
                // Ignore pure dev-dependencies (where every dep_kinds entry has kind == "dev")
                let mut has_non_dev = false;
                if let Some(kinds) = dep_obj.get("dep_kinds").and_then(MetaJson::as_arr) {
                    if kinds.is_empty() {
                        has_non_dev = true;
                    } else {
                        for k_item in kinds {
                            let kind_val = k_item
                                .as_obj()
                                .and_then(|ko| ko.get("kind"))
                                .and_then(MetaJson::as_str);
                            if kind_val != Some("dev") {
                                has_non_dev = true;
                            }
                        }
                    }
                } else {
                    has_non_dev = true;
                }

                if has_non_dev && let Some(dep_name) = id_to_name.get(dep_pkg_id) {
                    entry.normal_or_build_deps.insert(dep_name.clone());
                }
            }
        }
    }

    Ok(nodes_by_name)
}

fn collect_scanned_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<VirtualFile>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if name_str == ".godot"
            || name_str == "target"
            || name_str == "node_modules"
            || name_str == "build"
            || name_str == "build_staged"
        {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        if path.is_dir() {
            collect_scanned_files(root, &path, out)?;
        } else if path.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            let text_content = if BINARY_SKIP_EXTENSIONS.contains(&ext.as_str()) {
                None
            } else {
                fs::read_to_string(&path).ok()
            };
            out.push(VirtualFile {
                rel_path: rel,
                text_content,
            });
        }
    }
    Ok(())
}

fn collect_data_json_files(
    root: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_data_json_files(root, &path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            out.insert(rel, content);
        }
    }
    Ok(())
}

pub fn validate_architecture_snapshot(snap: &ArchitectureSnapshot) -> Vec<ArchViolation> {
    let mut violations = Vec::new();

    // --- 1. Cargo Workspace DAG & Pure-Rust Supply Chain ---
    if let Some(wp) = snap.manifests.get("wire_protocol")
        && !wp.runtime_and_build_deps.is_empty()
    {
        violations.push(ArchViolation {
            kind: ArchViolationKind::WireProtocolNonZeroDeps,
            detail: format!(
                "wire_protocol Cargo.toml must have 0 runtime/build deps, found {:?}",
                wp.runtime_and_build_deps
            ),
        });
    }
    if let Some(wp_node) = snap.resolved_nodes.get("wire_protocol")
        && !wp_node.normal_or_build_deps.is_empty()
    {
        violations.push(ArchViolation {
            kind: ArchViolationKind::WireProtocolNonZeroDeps,
            detail: format!(
                "wire_protocol resolved graph must have 0 runtime/build deps, found {:?}",
                wp_node.normal_or_build_deps
            ),
        });
    }

    let allowed_core_sim_deps: BTreeSet<&str> = ["wire_protocol", "lz4_flex", "xxhash-rust"]
        .into_iter()
        .collect();

    if let Some(cs) = snap.manifests.get("core_sim") {
        for dep in &cs.runtime_and_build_deps {
            if !allowed_core_sim_deps.contains(dep.as_str()) {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::CoreSimForbiddenDep,
                    detail: format!("core_sim Cargo.toml declares forbidden dependency '{dep}'"),
                });
            }
        }
    }
    if let Some(cs_node) = snap.resolved_nodes.get("core_sim") {
        for dep in &cs_node.normal_or_build_deps {
            if !allowed_core_sim_deps.contains(dep.as_str()) {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::CoreSimForbiddenDep,
                    detail: format!(
                        "core_sim resolved graph contains forbidden dependency '{dep}'"
                    ),
                });
            }
        }
    }

    if let Some(lz4_node) = snap.resolved_nodes.get("lz4_flex") {
        for forbidden_feat in ["alloc", "std", "frame"] {
            if lz4_node.features.contains(forbidden_feat) {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::Lz4FlexAllocOrStdFeatureLeak,
                    detail: format!(
                        "lz4_flex resolved with forbidden feature '{forbidden_feat}' (features={:?})",
                        lz4_node.features
                    ),
                });
            }
        }
    }

    // Check transitive closure of wire_protocol & core_sim for OS/std syscall crates
    for root_no_std in ["wire_protocol", "core_sim"] {
        let mut visited = BTreeSet::new();
        let mut stack = vec![root_no_std.to_string()];
        while let Some(cur) = stack.pop() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            if OS_SYSCALL_CRATES_FORBIDDEN_IN_NO_STD.contains(&cur.as_str()) {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::NoStdCrateTransitiveOsDep,
                    detail: format!(
                        "#![no_std] crate '{root_no_std}' transitively depends on OS crate '{cur}'"
                    ),
                });
            }
            if let Some(node) = snap.resolved_nodes.get(&cur) {
                for d in &node.normal_or_build_deps {
                    stack.push(d.clone());
                }
            }
        }
    }

    // verifier_rs & relay_server_rs must never depend on godot or sim_bridge_gdext
    for server_crate in ["verifier_rs", "relay_server_rs"] {
        if let Some(manifest) = snap.manifests.get(server_crate) {
            for dep in &manifest.runtime_and_build_deps {
                if dep == "godot" || dep == "sim_bridge_gdext" {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::ServerDependsOnGodotBridge,
                        detail: format!("'{server_crate}' must not depend on '{dep}'"),
                    });
                }
            }
        }
    }

    // dev_inspector & dev_mock_attestation must never be enabled in default features
    for (crate_name, manifest) in &snap.manifests {
        for feat in &manifest.default_features {
            if feat == "dev_inspector" || feat == "dev_mock_attestation" {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::ForbiddenDefaultFeature,
                    detail: format!(
                        "crate '{crate_name}' enables '{feat}' in default features (must be opt-in only)"
                    ),
                });
            }
        }
    }

    // Zero C/C++/OpenSSL/ring/aws-lc crates anywhere in Cargo.lock or resolved nodes
    for banned in FORBIDDEN_NATIVE_C_CRATES {
        if snap.lock_packages.contains(*banned) || snap.resolved_nodes.contains_key(*banned) {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenNativeOrCCrate,
                detail: format!(
                    "forbidden native/C/crypto crate '{banned}' present in dependency graph"
                ),
            });
        }
    }

    // --- 2. Structural, Shader, Asset, License, MultiMesh & Substitute-App Bans ---
    let mut bridge_allow_unsafe_count: u32 = 0;

    for vf in &snap.scanned_files {
        let rel = vf.rel_path.as_str();
        let rel_lower = rel.to_ascii_lowercase();

        // Substitute standalone Android app directories
        if rel.starts_with("app/src/main")
            || rel == "app/build.gradle"
            || rel == "app/build.gradle.kts"
        {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenSubstituteAndroidApp,
                detail: format!("forbidden standalone Android substitute app file: '{rel}'"),
            });
        }

        // Path-level bans (apply even to binary files!)
        if rel_lower.contains("addons/pixelfx") || rel_lower.contains("patchpixel") {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenPatternPixelfxOrFont,
                detail: format!(
                    "forbidden runtime pixelfx addon or non-MIT PatchPixel font path: '{rel}'"
                ),
            });
        }
        if (rel.starts_with("godot_client/")
            || rel.starts_with("assets_raw/")
            || rel.starts_with("tools/"))
            && (rel_lower.contains("universal-lpc")
                || rel_lower.contains("liberatedpixelcup")
                || rel_lower.contains("sheet_definitions")
                || rel_lower.ends_with(".js"))
        {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenPatternUniversalLpcOrCopyleft,
                detail: format!("forbidden Universal-LPC path or .js generator script: '{rel}'"),
            });
        }

        let Some(text) = vf.text_content.as_deref() else {
            continue;
        };

        // Shader-specific INSTANCE_COLOR ban
        if rel.ends_with(".gdshader") && text.contains("INSTANCE_COLOR") {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenShaderInstanceColor,
                detail: format!("shader '{rel}' uses nonexistent 'INSTANCE_COLOR' (use 'COLOR')"),
            });
        }

        // ImmediateMesh ban across godot_client/ and sim_bridge_gdext/
        if (rel.starts_with("godot_client/") || rel.starts_with("crates/sim_bridge_gdext/"))
            && text.contains("ImmediateMesh")
        {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenPatternImmediateMesh,
                detail: format!("forbidden 'ImmediateMesh' usage in '{rel}'"),
            });
        }

        // Runtime PixelFx node / PatchPixel font references
        for banned_pfx in [
            "addons/pixelfx",
            "PixelFx2D",
            "PixelFxAct2D",
            "PixelFxParticles2D",
            "PixelFxParticlesAct2D",
            "PatchPixel",
        ] {
            if (rel.starts_with("godot_client/") || rel.starts_with("crates/sim_bridge_gdext/"))
                && text.contains(banned_pfx)
            {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::ForbiddenPatternPixelfxOrFont,
                    detail: format!("forbidden '{banned_pfx}' reference in '{rel}'"),
                });
            }
        }

        // Universal-LPC & copyleft markers in godot_client/, assets_raw/, tools/ (excluding tools/pixelforge/README.md doc notes if any? No, check non-README or check exact markers)
        if (rel.starts_with("godot_client/")
            || rel.starts_with("assets_raw/")
            || rel.starts_with("tools/"))
            && !rel.ends_with("/README.md")
        {
            let lower_text = text.to_ascii_lowercase();
            for marker in ["universal-lpc", "liberatedpixelcup", "sheet_definitions"] {
                if lower_text.contains(marker) {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::ForbiddenPatternUniversalLpcOrCopyleft,
                        detail: format!("forbidden Universal-LPC marker '{marker}' in '{rel}'"),
                    });
                }
            }
            if contains_copyleft_marker(text) {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::ForbiddenPatternUniversalLpcOrCopyleft,
                    detail: format!("forbidden copyleft (GPL/CC-BY-SA/OGA-BY) marker in '{rel}'"),
                });
            }
        }

        // FORMAT_RGBA16UI & RGBA16F VAT bans
        if (rel.starts_with("godot_client/") || rel.starts_with("crates/sim_bridge_gdext/"))
            && (text.contains("FORMAT_RGBA16UI") || text.contains("RGBA16F"))
        {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenPatternRgba16UiOrVat,
                detail: format!("forbidden 'FORMAT_RGBA16UI' or 'RGBA16F' VAT usage in '{rel}'"),
            });
        }

        // Mid-match MultiMesh reallocation ban outside pool-init modules
        if (rel.starts_with("godot_client/") || rel.starts_with("crates/sim_bridge_gdext/"))
            && (text.contains("multimesh_allocate_data") || text.contains("set_instance_count"))
            && !is_allowed_multimesh_pool_init_file(rel)
        {
            violations.push(ArchViolation {
                kind: ArchViolationKind::ForbiddenMidMatchMultiMeshAlloc,
                detail: format!(
                    "forbidden mid-match 'multimesh_allocate_data'/'set_instance_count' outside pool init in '{rel}'"
                ),
            });
        }

        // Count #[allow(unsafe_code)] in sim_bridge_gdext (sole entry point <= 1 allowed)
        if rel.starts_with("crates/sim_bridge_gdext/src/") && rel.ends_with(".rs") {
            let count = text.matches("allow(unsafe_code)").count() as u32;
            bridge_allow_unsafe_count += count;
        }
    }

    if bridge_allow_unsafe_count > 1 {
        violations.push(ArchViolation {
            kind: ArchViolationKind::ExcessAllowUnsafeInBridge,
            detail: format!(
                "sim_bridge_gdext has {bridge_allow_unsafe_count} #[allow(unsafe_code)] attributes (max 1 in gdext_entry)"
            ),
        });
    }

    // --- 3. Milestone-Aware Cross-Reference Parity Across data/*.json ---
    validate_data_cross_references(&snap.data_json_files, &mut violations);

    violations
}

fn is_allowed_multimesh_pool_init_file(rel: &str) -> bool {
    rel.ends_with("multimesh_pool_init.rs")
        || rel.ends_with("multimesh_pools.rs")
        || rel.ends_with("match_pool_setup.gd")
}

fn contains_copyleft_marker(text: &str) -> bool {
    for needle in [
        "GNU General Public License",
        "CC-BY-SA",
        "CC BY-SA",
        "OGA-BY",
        "GPL-2",
        "GPL-3",
        "GPLv2",
        "GPLv3",
    ] {
        if text.contains(needle) {
            return true;
        }
    }
    false
}

fn validate_data_cross_references(
    data_files: &BTreeMap<String, String>,
    violations: &mut Vec<ArchViolation>,
) {
    if data_files.is_empty() {
        return;
    }

    let mut parsed_docs: BTreeMap<String, PureIntJsonValue> = BTreeMap::new();
    for (rel, content) in data_files {
        match parse_pure_int_json(content) {
            Ok(doc) => {
                parsed_docs.insert(rel.clone(), doc);
            }
            Err(e) => {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                    detail: format!("data file '{rel}' failed PureIntJson parse: {e:?}"),
                });
                return;
            }
        }
    }

    let mut known_units = BTreeSet::new();
    let mut known_structures = BTreeSet::new();
    let mut known_all_entities = BTreeSet::new();
    let mut canonical_structures = BTreeSet::new();
    let mut canonical_units = BTreeSet::new();
    let mut canonical_neutral_sub = BTreeSet::new();
    let mut canonical_amphibious_units: Vec<(String, String)> = Vec::new();
    let mut canonical_extends_variants: Vec<(String, String, bool)> = Vec::new();
    let mut extends_refs: Vec<(String, String, String)> = Vec::new();
    let mut producer_refs: Vec<(String, String, String)> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn collect_faction_obj(
        rel: &str,
        is_canonical_faction: bool,
        fdoc: &PureIntJsonValue,
        known_structures: &mut BTreeSet<String>,
        known_units: &mut BTreeSet<String>,
        known_all_entities: &mut BTreeSet<String>,
        canonical_structures: &mut BTreeSet<String>,
        canonical_units: &mut BTreeSet<String>,
        canonical_amphibious_units: &mut Vec<(String, String)>,
        canonical_extends_variants: &mut Vec<(String, String, bool)>,
        extends_refs: &mut Vec<(String, String, String)>,
        producer_refs: &mut Vec<(String, String, String)>,
        violations: &mut Vec<ArchViolation>,
    ) {
        let fid = fdoc
            .get_field("faction_id")
            .and_then(PureIntJsonValue::as_str)
            .unwrap_or("");
        if let Some(structures) = fdoc
            .get_field("structures")
            .and_then(PureIntJsonValue::as_array)
        {
            for item in structures {
                if let Some(id) = item.get_field("id").and_then(PureIntJsonValue::as_str) {
                    known_structures.insert(id.to_string());
                    known_all_entities.insert(id.to_string());
                    if is_canonical_faction {
                        canonical_structures.insert(id.to_string());
                    }
                }
            }
        }
        if let Some(units) = fdoc.get_field("units").and_then(PureIntJsonValue::as_array) {
            let mut armor_by_id: BTreeMap<String, String> = BTreeMap::new();
            for item in units {
                if let Some(id) = item.get_field("id").and_then(PureIntJsonValue::as_str)
                    && let Some(ac) = item
                        .get_field("armor_class")
                        .and_then(PureIntJsonValue::as_str)
                {
                    armor_by_id.insert(id.to_string(), ac.to_string());
                }
            }
            for item in units {
                if let Some(id) = item.get_field("id").and_then(PureIntJsonValue::as_str) {
                    known_units.insert(id.to_string());
                    known_all_entities.insert(id.to_string());
                    if is_canonical_faction {
                        canonical_units.insert(id.to_string());
                        if item.get_field("domain").and_then(PureIntJsonValue::as_str)
                            == Some("Amphibious")
                        {
                            canonical_amphibious_units.push((fid.to_string(), id.to_string()));
                        }
                    }
                    let has_extends = if let Some(parent) =
                        item.get_field("extends").and_then(PureIntJsonValue::as_str)
                    {
                        extends_refs.push((rel.to_string(), id.to_string(), parent.to_string()));
                        if is_canonical_faction {
                            let effective_ac = item
                                .get_field("armor_class")
                                .and_then(PureIntJsonValue::as_str)
                                .or_else(|| armor_by_id.get(parent).map(String::as_str));
                            let is_infantry = effective_ac == Some("Infantry_Unarmored");
                            canonical_extends_variants.push((
                                id.to_string(),
                                parent.to_string(),
                                is_infantry,
                            ));
                        }
                        true
                    } else {
                        false
                    };
                    if let Some(prod_val) = item.get_field("produced_by") {
                        if let Some(prod_arr) = prod_val.as_array() {
                            for p in prod_arr {
                                if let Some(p_id) = p.as_str() {
                                    producer_refs.push((
                                        rel.to_string(),
                                        id.to_string(),
                                        p_id.to_string(),
                                    ));
                                }
                            }
                        } else {
                            violations.push(ArchViolation {
                                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                                detail: format!(
                                    "unit '{id}' in '{rel}' must declare 'produced_by' as string[]"
                                ),
                            });
                        }
                    } else if !has_extends {
                        violations.push(ArchViolation {
                            kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                            detail: format!(
                                "unit '{id}' in '{rel}' must declare 'produced_by' as string[]"
                            ),
                        });
                    }
                }
            }
        }
    }

    for (rel, doc) in &parsed_docs {
        let is_canonical_faction = matches!(
            rel.as_str(),
            "data/factions/atc.json" | "data/factions/vid.json" | "data/factions/hfs.json"
        );
        if rel.starts_with("data/factions/") || rel == "data/neutral_and_sub_entities.json" {
            if let Some(factions_arr) = doc
                .get_field("factions")
                .and_then(PureIntJsonValue::as_array)
            {
                for fdoc in factions_arr {
                    collect_faction_obj(
                        rel,
                        is_canonical_faction,
                        fdoc,
                        &mut known_structures,
                        &mut known_units,
                        &mut known_all_entities,
                        &mut canonical_structures,
                        &mut canonical_units,
                        &mut canonical_amphibious_units,
                        &mut canonical_extends_variants,
                        &mut extends_refs,
                        &mut producer_refs,
                        violations,
                    );
                }
            } else {
                collect_faction_obj(
                    rel,
                    is_canonical_faction,
                    doc,
                    &mut known_structures,
                    &mut known_units,
                    &mut known_all_entities,
                    &mut canonical_structures,
                    &mut canonical_units,
                    &mut canonical_amphibious_units,
                    &mut canonical_extends_variants,
                    &mut extends_refs,
                    &mut producer_refs,
                    violations,
                );
            }
            if let Some(neutrals) = doc
                .get_field("entities")
                .and_then(PureIntJsonValue::as_array)
            {
                for item in neutrals {
                    if let Some(id) = item.get_field("id").and_then(PureIntJsonValue::as_str) {
                        known_all_entities.insert(id.to_string());
                        if rel == "data/neutral_and_sub_entities.json" {
                            canonical_neutral_sub.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }

    for (rel, unit_id, parent_id) in extends_refs {
        if !known_units.contains(&parent_id) {
            violations.push(ArchViolation {
                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                detail: format!(
                    "unit '{unit_id}' in '{rel}' extends unknown parent unit '{parent_id}'"
                ),
            });
        }
    }

    for (rel, unit_id, prod_id) in producer_refs {
        if !known_structures.is_empty() && !known_structures.contains(&prod_id) {
            violations.push(ArchViolation {
                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                detail: format!(
                    "unit '{unit_id}' in '{rel}' references unknown producer structure '{prod_id}'"
                ),
            });
        }
    }

    let full_149_roster_present = parsed_docs.contains_key("data/factions/atc.json")
        && parsed_docs.contains_key("data/factions/vid.json")
        && parsed_docs.contains_key("data/factions/hfs.json")
        && parsed_docs.contains_key("data/neutral_and_sub_entities.json");

    if !known_all_entities.is_empty() {
        if let Some(sockets_doc) = parsed_docs.get("data/sockets_m02_tables.json")
            && let Some(bindings) = sockets_doc
                .get_field("entity_socket_bindings")
                .and_then(PureIntJsonValue::as_object)
        {
            // Every socket-bearing structure in any milestone faction file (including vertical_slice_mini.json)
            // MUST have a valid canonical binding in `data/sockets_m02_tables.json`.
            for sid in &known_structures {
                let requires_socket_binding = sid.ends_with("_supply_refinery")
                    || sid.ends_with("_infantry_barracks")
                    || sid.ends_with("_war_factory")
                    || sid.ends_with("_tactical_airfield")
                    || sid.ends_with("_naval_shipyard")
                    || sid.ends_with("_garrison_bunker")
                    || sid == "hfs_tbm_tunnel_hub";
                if requires_socket_binding && !bindings.contains_key(sid) {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                        detail: format!(
                            "faction socket-bearing structure '{sid}' is missing from sockets_m02_tables.json entity_socket_bindings"
                        ),
                    });
                }
            }

            if full_149_roster_present {
                for entity_id in bindings.keys() {
                    if !known_all_entities.contains(entity_id) {
                        violations.push(ArchViolation {
                            kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                            detail: format!(
                                "sockets_m02_tables.json references unknown entity ID '{entity_id}'"
                            ),
                        });
                    }
                }
            }
        }

        if let Some(manifest_doc) = parsed_docs.get("data/asset_manifest.json")
            && let Some(entries) = manifest_doc
                .get_field("entities")
                .and_then(PureIntJsonValue::as_object)
        {
            for (entity_id, entry_val) in entries {
                if !known_all_entities.contains(entity_id) {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                        detail: format!(
                            "asset_manifest.json contains dangling entity ID '{entity_id}'"
                        ),
                    });
                }
                if let Some(visual_parent) = entry_val
                    .get_field("extends_visual_hull")
                    .and_then(PureIntJsonValue::as_str)
                    && !known_all_entities.contains(visual_parent)
                {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                        detail: format!(
                            "asset_manifest.json entity '{entity_id}' references unknown extends_visual_hull '{visual_parent}'"
                        ),
                    });
                }
            }

            if full_149_roster_present {
                let canonical_all: BTreeSet<String> = canonical_structures
                    .iter()
                    .chain(canonical_units.iter())
                    .chain(canonical_neutral_sub.iter())
                    .cloned()
                    .collect();

                if canonical_structures.len() != 48
                    || canonical_units.len() != 87
                    || canonical_neutral_sub.len() != 14
                    || canonical_all.len() != 149
                {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                        detail: format!(
                            "canonical 149-roster count mismatch: structures={} (exp 48), units={} (exp 87), neutral_sub={} (exp 14), total={} (exp 149)",
                            canonical_structures.len(),
                            canonical_units.len(),
                            canonical_neutral_sub.len(),
                            canonical_all.len()
                        ),
                    });
                }

                for cid in &canonical_all {
                    if !entries.contains_key(cid) {
                        violations.push(ArchViolation {
                            kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                            detail: format!(
                                "asset_manifest.json is missing canonical entity ID '{cid}'"
                            ),
                        });
                    }
                }

                for (fid, uid) in &canonical_amphibious_units {
                    if let Some(eval) = entries.get(uid) {
                        let expected_atlas = format!("{fid}_units_atlas");
                        let actual_atlas = eval
                            .get_field("atlas_id")
                            .and_then(PureIntJsonValue::as_str)
                            .unwrap_or("");
                        if actual_atlas != expected_atlas {
                            violations.push(ArchViolation {
                                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                                detail: format!(
                                    "amphibious unit '{uid}' must belong to '{expected_atlas}', got '{actual_atlas}'"
                                ),
                            });
                        }
                    }
                }

                // Track per-atlas frame index ranges `[start..end)` to detect any LUT overlap or `> 2047` overflow
                let mut used_ranges_by_atlas: BTreeMap<String, Vec<(String, i64, i64)>> =
                    BTreeMap::new();
                for (eid, eval) in entries {
                    let atlas_id = eval
                        .get_field("atlas_id")
                        .and_then(PureIntJsonValue::as_str)
                        .unwrap_or("");
                    let owns_hull = eval.get_field("base_frame_idx").is_some()
                        || eval.get_field("extends_visual_hull").is_none();
                    if owns_hull
                        && let Some(base_idx) = eval
                            .get_field("base_frame_idx")
                            .and_then(PureIntJsonValue::as_i64)
                    {
                        let is_inf = eval
                            .get_field("greybox_pixel_profile")
                            .and_then(|p| p.get_field("infantry_paper_doll"))
                            .and_then(PureIntJsonValue::as_bool)
                            .unwrap_or(false);
                        let hull_dirs = eval
                            .get_field("hull_directions")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(16);
                        let roll_states = eval
                            .get_field("roll_bank_states")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(1);
                        let hull_count = if is_inf {
                            128
                        } else if atlas_id.ends_with("_buildings_atlas")
                            || atlas_id == "map_neutral_props_atlas"
                            || eid.ends_with("_shipyard")
                        {
                            if eid.starts_with("neutral_ore_") || eid.starts_with("sub_") {
                                1
                            } else {
                                4
                            }
                        } else {
                            hull_dirs * roll_states
                        };
                        let end_idx = base_idx + hull_count;
                        if base_idx < 0 || end_idx > 2_048 {
                            violations.push(ArchViolation {
                                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                                detail: format!(
                                    "asset_manifest.json entity '{eid}' hull frame range [{base_idx}..{end_idx}) exceeds 2048 LUT cap"
                                ),
                            });
                        }
                        used_ranges_by_atlas
                            .entry(atlas_id.to_string())
                            .or_default()
                            .push((eid.clone(), base_idx, end_idx));
                    }
                    let t_dirs = eval
                        .get_field("turret_directions")
                        .and_then(PureIntJsonValue::as_i64)
                        .unwrap_or(0);
                    if t_dirs > 0
                        && let Some(t_base) = eval
                            .get_field("turret_base_frame_idx")
                            .and_then(PureIntJsonValue::as_i64)
                    {
                        let t_end = t_base + t_dirs + 1; // +1 barrel_droop frame
                        if t_base < 0 || t_end > 2_048 {
                            violations.push(ArchViolation {
                                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                                detail: format!(
                                    "asset_manifest.json entity '{eid}' turret frame range [{t_base}..{t_end}) exceeds 2048 LUT cap"
                                ),
                            });
                        }
                        used_ranges_by_atlas
                            .entry(atlas_id.to_string())
                            .or_default()
                            .push((format!("{eid}#turret"), t_base, t_end));
                    }
                }
                for (atlas_id, mut ranges) in used_ranges_by_atlas {
                    ranges.sort_by_key(|r| r.1);
                    for pair in ranges.windows(2) {
                        let a = &pair[0];
                        let b = &pair[1];
                        if a.2 > b.1 {
                            violations.push(ArchViolation {
                                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                                detail: format!(
                                    "atlas '{atlas_id}' LUT overlap between '{}' [{}, {}) and '{}' [{}, {})",
                                    a.0, a.1, a.2, b.0, b.1, b.2
                                ),
                            });
                        }
                    }
                }

                for (vid, parent_id, is_infantry) in &canonical_extends_variants {
                    let Some(eval) = entries.get(vid) else {
                        continue;
                    };
                    let visual_parent = eval
                        .get_field("extends_visual_hull")
                        .and_then(PureIntJsonValue::as_str);
                    if visual_parent != Some(parent_id.as_str()) {
                        violations.push(ArchViolation {
                            kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                            detail: format!(
                                "variant '{vid}' must declare extends_visual_hull='{parent_id}' in asset_manifest.json"
                            ),
                        });
                    }
                    if *is_infantry {
                        let child_base = eval
                            .get_field("base_frame_idx")
                            .and_then(PureIntJsonValue::as_i64);
                        let parent_base = entries
                            .get(parent_id)
                            .and_then(|pv| pv.get_field("base_frame_idx"))
                            .and_then(PureIntJsonValue::as_i64);
                        match (child_base, parent_base) {
                            (Some(cb), Some(pb)) if cb != pb => {}
                            _ => {
                                violations.push(ArchViolation {
                                    kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                                    detail: format!(
                                        "infantry variant '{vid}' must bind its own distinct 128-frame base_frame_idx slice in asset_manifest.json"
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // Validate M09a `vfx_flipbook_atlas` & `vfx_clips` schema when present in data/asset_manifest.json
    if let Some(manifest_doc) = parsed_docs.get("data/asset_manifest.json")
        && (manifest_doc.get_field("vfx_flipbook_atlas").is_some()
            || manifest_doc.get_field("vfx_clips").is_some()
            || manifest_doc.get_field("atlases").is_some())
        && let Err(err) = crate::validate_ruleset::validate_asset_manifest_document(
            "data/asset_manifest.json",
            manifest_doc,
        )
    {
        violations.push(ArchViolation {
            kind: ArchViolationKind::DataJsonParseOrIdMismatch,
            detail: err,
        });
    }

    // Cross-reference all milestone-present data/scenarios/*.json against registry, maps, and HUD control allowlist
    let mut scenario_entries: Vec<(&str, ScenarioDefinition)> = Vec::new();
    for (rel, doc) in &parsed_docs {
        if rel.starts_with("data/scenarios/") {
            match ScenarioDefinition::from_json_value(doc) {
                Ok(scen) => scenario_entries.push((rel.as_str(), scen)),
                Err(e) => {
                    violations.push(ArchViolation {
                        kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                        detail: format!("scenario '{rel}' failed schema parse: {e:?}"),
                    });
                }
            }
        }
    }

    if !scenario_entries.is_empty() {
        let mut reg = FactionRegistry::new();
        for (rel, doc) in &parsed_docs {
            if matches!(
                rel.as_str(),
                "data/factions/atc.json" | "data/factions/vid.json" | "data/factions/hfs.json"
            ) {
                let _ = reg.load_json_value(doc, false);
            } else if rel == "data/neutral_and_sub_entities.json" {
                let _ = reg.load_neutral_and_sub_entities_value(doc);
            } else if rel == "data/general_powers.json" {
                let _ = reg.load_general_powers_value(doc);
            }
        }

        let needed_full_maps: BTreeSet<String> = scenario_entries
            .iter()
            .filter(|(_, s)| !s.tunnel_pairs.is_empty())
            .map(|(_, s)| s.map_id.clone())
            .collect();
        let mut maps_by_id: BTreeMap<String, OfficialMapData> = BTreeMap::new();
        let mut map_presets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut map_bridge_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut map_dam_counts: BTreeMap<String, usize> = BTreeMap::new();
        for (rel, doc) in &parsed_docs {
            if rel.starts_with("data/maps/")
                && let Some(mid) = doc.get_field("map_id").and_then(PureIntJsonValue::as_str)
            {
                let presets = doc
                    .get_field("spawn_presets")
                    .and_then(PureIntJsonValue::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| {
                                p.get_field("preset_id").and_then(PureIntJsonValue::as_str)
                            })
                            .map(String::from)
                            .collect::<BTreeSet<String>>()
                    })
                    .unwrap_or_default();
                map_presets.insert(mid.to_string(), presets);
                map_bridge_counts.insert(
                    mid.to_string(),
                    doc.get_field("bridges")
                        .and_then(PureIntJsonValue::as_array)
                        .map_or(0, |a| a.len()),
                );
                map_dam_counts.insert(
                    mid.to_string(),
                    doc.get_field("dams")
                        .and_then(PureIntJsonValue::as_array)
                        .map_or(0, |a| a.len()),
                );
                if needed_full_maps.contains(mid)
                    && let Ok(map) = OfficialMapData::from_json_value(doc)
                {
                    maps_by_id.insert(map.map_id.clone(), map);
                }
            }
        }

        let empty_maps = BTreeMap::new();
        let mut scen_errs = Vec::new();
        for (rel, scen) in &scenario_entries {
            if !map_presets.is_empty() {
                match map_presets.get(&scen.map_id) {
                    None => scen_errs.push(format!(
                        "'{rel}' references missing map JSON for map_id '{}'",
                        scen.map_id
                    )),
                    Some(pset) if !pset.contains(&scen.spawn_preset) => scen_errs.push(format!(
                        "'{rel}' references unknown spawn_preset '{}' for map '{}'",
                        scen.spawn_preset, scen.map_id
                    )),
                    _ => {}
                }
            }
            if let Some(&b_cnt) = map_bridge_counts.get(&scen.map_id) {
                for bs in &scen.initial_bridge_states {
                    if (bs.bridge_id as usize) >= b_cnt {
                        scen_errs.push(format!(
                            "'{rel}' initial_bridge_states references out-of-range bridge_id {} on '{}'",
                            bs.bridge_id, scen.map_id
                        ));
                    }
                }
            }
            let _ = map_dam_counts;
            let map_arg = if !scen.tunnel_pairs.is_empty() {
                &maps_by_id
            } else {
                &empty_maps
            };
            crate::validate_ruleset::validate_scenario_cross_references(
                rel,
                scen,
                &reg,
                map_arg,
                &mut scen_errs,
            );
        }
        for detail in scen_errs {
            violations.push(ArchViolation {
                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                detail,
            });
        }
    }

    // Validate data/i18n/{en,ar}.json parity & cross-references when present
    let i18n_en = parsed_docs.get("data/i18n/en.json");
    let i18n_ar = parsed_docs.get("data/i18n/ar.json");
    match (i18n_en, i18n_ar) {
        (Some(en_doc), Some(ar_doc)) => {
            let mut i18n_errs = Vec::new();
            if let Err(e) =
                crate::validate_ruleset::validate_i18n_document("data/i18n/en.json", en_doc)
            {
                i18n_errs.push(e);
            }
            if let Err(e) =
                crate::validate_ruleset::validate_i18n_document("data/i18n/ar.json", ar_doc)
            {
                i18n_errs.push(e);
            }
            if i18n_errs.is_empty() {
                let mut reg = FactionRegistry::new();
                for (rel, doc) in &parsed_docs {
                    if matches!(
                        rel.as_str(),
                        "data/factions/atc.json"
                            | "data/factions/vid.json"
                            | "data/factions/hfs.json"
                    ) {
                        let _ = reg.load_json_value(doc, false);
                    } else if rel == "data/neutral_and_sub_entities.json" {
                        let _ = reg.load_neutral_and_sub_entities_value(doc);
                    } else if rel == "data/general_powers.json" {
                        let _ = reg.load_general_powers_value(doc);
                    }
                }
                let map_ids: BTreeSet<String> = parsed_docs
                    .iter()
                    .filter(|(rel, _)| rel.starts_with("data/maps/"))
                    .filter_map(|(_, doc)| {
                        doc.get_field("map_id")
                            .and_then(PureIntJsonValue::as_str)
                            .map(String::from)
                    })
                    .collect();
                let scen_refs: Vec<&ScenarioDefinition> =
                    scenario_entries.iter().map(|(_, s)| s).collect();
                crate::validate_ruleset::validate_i18n_cross_references(
                    en_doc,
                    ar_doc,
                    &reg,
                    parsed_docs.contains_key("data/balance_matrix.json"),
                    &map_ids,
                    &scen_refs,
                    &mut i18n_errs,
                );
            }
            for detail in i18n_errs {
                violations.push(ArchViolation {
                    kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                    detail,
                });
            }
        }
        (Some(_), None) | (None, Some(_)) => {
            violations.push(ArchViolation {
                kind: ArchViolationKind::DataJsonParseOrIdMismatch,
                detail: "data/i18n/ must contain both en.json and ar.json".to_string(),
            });
        }
        (None, None) => {}
    }
}

fn clean_baseline_snapshot() -> ArchitectureSnapshot {
    let mut manifests = BTreeMap::new();
    manifests.insert(
        "wire_protocol".to_string(),
        CrateManifestSummary {
            name: "wire_protocol".to_string(),
            runtime_and_build_deps: BTreeSet::new(),
            default_features: BTreeSet::new(),
        },
    );
    manifests.insert(
        "core_sim".to_string(),
        CrateManifestSummary {
            name: "core_sim".to_string(),
            runtime_and_build_deps: ["wire_protocol", "lz4_flex", "xxhash-rust"]
                .into_iter()
                .map(String::from)
                .collect(),
            default_features: BTreeSet::new(),
        },
    );

    let mut resolved_nodes = BTreeMap::new();
    resolved_nodes.insert(
        "wire_protocol".to_string(),
        ResolvedNode {
            features: BTreeSet::new(),
            normal_or_build_deps: BTreeSet::new(),
        },
    );
    resolved_nodes.insert(
        "lz4_flex".to_string(),
        ResolvedNode {
            features: ["safe-encode", "safe-decode", "checked-decode"]
                .into_iter()
                .map(String::from)
                .collect(),
            normal_or_build_deps: BTreeSet::new(),
        },
    );
    resolved_nodes.insert(
        "xxhash-rust".to_string(),
        ResolvedNode {
            features: ["xxh64"].into_iter().map(String::from).collect(),
            normal_or_build_deps: BTreeSet::new(),
        },
    );
    resolved_nodes.insert(
        "core_sim".to_string(),
        ResolvedNode {
            features: BTreeSet::new(),
            normal_or_build_deps: ["wire_protocol", "lz4_flex", "xxhash-rust"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
    );

    ArchitectureSnapshot {
        manifests,
        lock_packages: [
            "wire_protocol",
            "core_sim",
            "lz4_flex",
            "xxhash-rust",
            "syn",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        resolved_nodes,
        scanned_files: Vec::new(),
        data_json_files: BTreeMap::new(),
    }
}

fn assert_probe_rejected<F>(
    name: &str,
    expected: ArchViolationKind,
    mutate: F,
) -> Result<(), String>
where
    F: FnOnce(&mut ArchitectureSnapshot),
{
    let mut snap = clean_baseline_snapshot();
    mutate(&mut snap);
    let violations = validate_architecture_snapshot(&snap);
    if violations.iter().any(|v| v.kind == expected) {
        Ok(())
    } else {
        Err(format!(
            "self-test probe '{name}' FAILED to trigger {expected:?} (got {violations:?})"
        ))
    }
}

fn run_self_tests() -> Result<String, String> {
    let base = clean_baseline_snapshot();
    let base_violations = validate_architecture_snapshot(&base);
    if !base_violations.is_empty() {
        return Err(format!(
            "clean baseline snapshot unexpectedly failed: {base_violations:?}"
        ));
    }

    let mut probes_passed: u32 = 0;

    // 1. wire_protocol non-zero dep
    assert_probe_rejected(
        "wire_protocol_dep",
        ArchViolationKind::WireProtocolNonZeroDeps,
        |s| {
            s.manifests
                .get_mut("wire_protocol")
                .unwrap()
                .runtime_and_build_deps
                .insert("xxhash-rust".to_string());
        },
    )?;
    probes_passed += 1;

    // 2. core_sim forbidden dep
    assert_probe_rejected(
        "core_sim_godot_dep",
        ArchViolationKind::CoreSimForbiddenDep,
        |s| {
            s.manifests
                .get_mut("core_sim")
                .unwrap()
                .runtime_and_build_deps
                .insert("godot".to_string());
        },
    )?;
    probes_passed += 1;

    // 3. lz4_flex "alloc" feature unification leak
    assert_probe_rejected(
        "lz4_flex_alloc_leak",
        ArchViolationKind::Lz4FlexAllocOrStdFeatureLeak,
        |s| {
            s.resolved_nodes
                .get_mut("lz4_flex")
                .unwrap()
                .features
                .insert("alloc".to_string());
        },
    )?;
    probes_passed += 1;

    // 4. core_sim transitive libc OS dep
    assert_probe_rejected(
        "core_sim_libc_leak",
        ArchViolationKind::NoStdCrateTransitiveOsDep,
        |s| {
            s.resolved_nodes
                .get_mut("lz4_flex")
                .unwrap()
                .normal_or_build_deps
                .insert("libc".to_string());
        },
    )?;
    probes_passed += 1;

    // 5. relay_server_rs depending on sim_bridge_gdext
    assert_probe_rejected(
        "server_depends_on_gdext",
        ArchViolationKind::ServerDependsOnGodotBridge,
        |s| {
            s.manifests.insert(
                "relay_server_rs".to_string(),
                CrateManifestSummary {
                    name: "relay_server_rs".to_string(),
                    runtime_and_build_deps: ["sim_bridge_gdext"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                    default_features: BTreeSet::new(),
                },
            );
        },
    )?;
    probes_passed += 1;

    // 6. dev_mock_attestation / dev_inspector enabled by default
    assert_probe_rejected(
        "default_dev_mock_attestation",
        ArchViolationKind::ForbiddenDefaultFeature,
        |s| {
            s.manifests.insert(
                "relay_server_rs".to_string(),
                CrateManifestSummary {
                    name: "relay_server_rs".to_string(),
                    runtime_and_build_deps: BTreeSet::new(),
                    default_features: ["dev_mock_attestation"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                },
            );
        },
    )?;
    probes_passed += 1;

    // 7. Forbidden C / OpenSSL / ring crates in Cargo.lock
    for c_crate in ["cc", "ring", "openssl-sys"] {
        assert_probe_rejected(c_crate, ArchViolationKind::ForbiddenNativeOrCCrate, |s| {
            s.lock_packages.insert(c_crate.to_string());
        })?;
        probes_passed += 1;
    }

    // 8. INSTANCE_COLOR in .gdshader
    assert_probe_rejected(
        "shader_instance_color",
        ArchViolationKind::ForbiddenShaderInstanceColor,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "godot_client/shaders/pixel_sprite_25d_lit.gdshader".to_string(),
                text_content: Some("void fragment() { ALBEDO = INSTANCE_COLOR.rgb; }".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 9. ImmediateMesh in godot_client
    assert_probe_rejected(
        "immediate_mesh",
        ArchViolationKind::ForbiddenPatternImmediateMesh,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "godot_client/scripts/tactical_overlay.gd".to_string(),
                text_content: Some("var m := ImmediateMesh.new()".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 10. Runtime addons/pixelfx or PatchPixel font
    assert_probe_rejected(
        "runtime_pixelfx_addon",
        ArchViolationKind::ForbiddenPatternPixelfxOrFont,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "godot_client/addons/pixelfx/plugin.cfg".to_string(),
                text_content: Some("[plugin]\nname=\"PixelFx2D\"".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 11. Universal-LPC / CC-BY-SA / GPL-3.0 / .js generator script
    assert_probe_rejected(
        "universal_lpc_copyleft",
        ArchViolationKind::ForbiddenPatternUniversalLpcOrCopyleft,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "assets_raw/sprites/CREDITS.txt".to_string(),
                text_content: Some(
                    "Derived from Universal-LPC licensed under CC-BY-SA and GPL-3.0".to_string(),
                ),
            });
        },
    )?;
    probes_passed += 1;

    assert_probe_rejected(
        "tools_js_generator",
        ArchViolationKind::ForbiddenPatternUniversalLpcOrCopyleft,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "tools/lpc_gen.js".to_string(),
                text_content: Some("console.log('sheet');".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 12. FORMAT_RGBA16UI
    assert_probe_rejected(
        "format_rgba16ui",
        ArchViolationKind::ForbiddenPatternRgba16UiOrVat,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "crates/sim_bridge_gdext/src/lut.rs".to_string(),
                text_content: Some("let fmt = Image::FORMAT_RGBA16UI;".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 13. Mid-match multimesh_allocate_data outside init
    assert_probe_rejected(
        "mid_match_multimesh_allocate",
        ArchViolationKind::ForbiddenMidMatchMultiMeshAlloc,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "crates/sim_bridge_gdext/src/render_sync.rs".to_string(),
                text_content: Some("rs.multimesh_allocate_data(rid, 512);".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 14. Substitute Android Compose app directory
    assert_probe_rejected(
        "substitute_android_compose_dir",
        ArchViolationKind::ForbiddenSubstituteAndroidApp,
        |s| {
            s.scanned_files.push(VirtualFile {
                rel_path: "app/src/main/java/com/ironhorizon/MainActivity.kt".to_string(),
                text_content: Some("class MainActivity".to_string()),
            });
        },
    )?;
    probes_passed += 1;

    // 15. Dangling entity / socket ID in data/*.json
    assert_probe_rejected(
        "dangling_entity_and_socket_id",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/factions/atc.json".to_string(),
                r#"{
                    "structures": [{"id": "atc_war_factory"}],
                    "units": [{"id": "atc_vanguard_prism_mbt", "extends": "atc_missing_parent", "produced_by": ["atc_war_factory"]}]
                }"#
                .to_string(),
            );
            s.data_json_files.insert(
                "data/asset_manifest.json".to_string(),
                r#"{"entities": {"atc_ghost_nonexistent": {"base_frame_idx": 0}}}"#.to_string(),
            );
        },
    )?;
    probes_passed += 1;

    // 16. Socket-bearing structure in vertical_slice_mini.json missing from sockets_m02_tables.json
    assert_probe_rejected(
        "vertical_slice_unbound_socket_structure",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/sockets_m02_tables.json".to_string(),
                r#"{"entity_socket_bindings": {"atc_war_factory": "war_factory_rollout"}}"#
                    .to_string(),
            );
            s.data_json_files.insert(
                "data/factions/vertical_slice_mini.json".to_string(),
                r#"{
                    "factions": [{
                        "faction_id": "atc",
                        "structures": [
                            {"id": "atc_war_factory"},
                            {"id": "atc_rogue_supply_refinery"}
                        ],
                        "units": []
                    }]
                }"#
                .to_string(),
            );
        },
    )?;
    probes_passed += 1;

    // 17. Full-149 parity: missing entity or amphibious unit in naval atlas must fail
    assert_probe_rejected(
        "full_149_missing_manifest_and_amphibious_atlas",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/factions/atc.json".to_string(),
                r#"{
                    "faction_id": "atc",
                    "structures": [{"id": "atc_war_factory"}],
                    "units": [{"id": "atc_riptide_hover_ifv", "domain": "Amphibious", "produced_by": ["atc_war_factory"]}]
                }"#
                .to_string(),
            );
            s.data_json_files.insert(
                "data/factions/vid.json".to_string(),
                r#"{"faction_id": "vid", "structures": [], "units": []}"#.to_string(),
            );
            s.data_json_files.insert(
                "data/factions/hfs.json".to_string(),
                r#"{"faction_id": "hfs", "structures": [], "units": []}"#.to_string(),
            );
            s.data_json_files.insert(
                "data/neutral_and_sub_entities.json".to_string(),
                r#"{"entities": [{"id": "neutral_ore_standard"}]}"#.to_string(),
            );
            s.data_json_files.insert(
                "data/asset_manifest.json".to_string(),
                r#"{"entities": {"atc_riptide_hover_ifv": {"atlas_id": "atc_naval_atlas", "base_frame_idx": 0}}}"#
                    .to_string(),
            );
        },
    )?;
    probes_passed += 1;

    // 18. Dangling scenario control_id or prototype reference in data/scenarios/*.json
    assert_probe_rejected(
        "scenario_invalid_control_and_dangling_prototype",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/factions/atc.json".to_string(),
                r#"{
                    "faction_id": "atc",
                    "structures": [{"id": "atc_war_factory"}],
                    "units": [{"id": "atc_vanguard_mbt", "produced_by": ["atc_war_factory"]}]
                }"#
                .to_string(),
            );
            s.data_json_files.insert(
                "data/scenarios/bad_probe.json".to_string(),
                r#"{
                    "schema_version": 1,
                    "scenario_id": "bad_probe",
                    "category": "tutorial",
                    "title_key": "T",
                    "briefing_key": "B",
                    "faction_id": "atc",
                    "map_id": "official_scorched_wadi",
                    "spawn_preset": "1v1",
                    "seed": 1,
                    "initial_camera_focus_cm": [4500, 4500],
                    "players": [{"slot": 0, "team_id": 0, "faction_id": "atc"}],
                    "objectives": [],
                    "triggers": [{
                        "id": "t1",
                        "conditions": [{"kind": "EntityCountAtLeast", "player_slot": 0, "prototype_id": "atc_nonexistent", "threshold": 1}],
                        "actions": [{"kind": "HighlightHudControl", "control_id": "btn_illegal"}]
                    }]
                }"#
                .to_string(),
            );
        },
    )?;
    probes_passed += 1;

    // 19. Invalid `vfx_flipbook_atlas` / `vfx_clips` (> 2047 frame_idx, > 192 px, forbidden category, or atlases != 10)
    assert_probe_rejected(
        "vfx_manifest_frame_overflow_and_oversized",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/asset_manifest.json".to_string(),
                r#"{
                    "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{}},
                    "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":false,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                    "vfx_clips": {"bad":{"category":"explosions","buffer_kind":"light","base_frame_idx":2046,"frame_count":4,"frame_size_px":[256,256],"ticks_per_frame":2,"total_duration_ticks":8}}
                }"#
                .to_string(),
            );
        },
    )?;
    probes_passed += 1;

    assert_probe_rejected(
        "vfx_manifest_forbidden_category_and_nested_atlas",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/asset_manifest.json".to_string(),
                r#"{
                    "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{},"vfx_flipbook_atlas":{}},
                    "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":false,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                    "vfx_clips": {"bad":{"category":"arcane","buffer_kind":"light","base_frame_idx":0,"frame_count":4,"frame_size_px":[64,64],"ticks_per_frame":2,"total_duration_ticks":8}}
                }"#
                .to_string(),
            );
        },
    )?;
    probes_passed += 1;

    // 20. Incomplete i18n pair (en.json without ar.json)
    assert_probe_rejected(
        "i18n_missing_ar_pair",
        ArchViolationKind::DataJsonParseOrIdMismatch,
        |s| {
            s.data_json_files.insert(
                "data/i18n/en.json".to_string(),
                r#"{"schema_version": 1, "locale": "en", "direction": "ltr"}"#.to_string(),
            );
        },
    )?;
    probes_passed += 1;

    Ok(format!(
        "all {probes_passed} in-memory synthetic violation probes deterministically rejected"
    ))
}
