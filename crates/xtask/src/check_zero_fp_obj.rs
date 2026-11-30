use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TargetArch {
    X86_64,
    Aarch64,
}

#[derive(Clone, Debug)]
pub struct DisasmAuditSummary {
    pub target_triple: String,
    pub object_members_inspected: u32,
    pub disassembled_instructions: u64,
    pub fp_violations: Vec<String>,
}

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let objdump_bin = resolve_llvm_objdump()?;
    let targets = [
        ("x86_64-unknown-linux-gnu", TargetArch::X86_64),
        ("aarch64-linux-android", TargetArch::Aarch64),
    ];

    let mut summaries = Vec::new();
    for (triple, arch) in targets {
        let rlib_path = ensure_and_find_core_sim_rlib(workspace_root, triple)?;
        let summary =
            audit_rlib_with_llvm_objdump(workspace_root, &objdump_bin, triple, arch, &rlib_path)?;
        if summary.object_members_inspected == 0 {
            return Err(format!(
                "0 `.o` object members found inside {} for {triple}",
                rlib_path.display()
            ));
        }
        if summary.disassembled_instructions == 0 {
            return Err(format!(
                "0 disassembled instructions found inside {} for {triple}",
                rlib_path.display()
            ));
        }
        if !summary.fp_violations.is_empty() {
            return Err(format!(
                "detected {} floating-point instructions in {triple} ({}):\n  {}",
                summary.fp_violations.len(),
                rlib_path.display(),
                summary
                    .fp_violations
                    .iter()
                    .take(20)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n  ")
            ));
        }
        summaries.push(summary);
    }

    let report: Vec<String> = summaries
        .iter()
        .map(|s| {
            format!(
                "{}: {} .o members, {} insns, 0 FP ops",
                s.target_triple, s.object_members_inspected, s.disassembled_instructions
            )
        })
        .collect();

    Ok(report.join(" | "))
}

fn resolve_llvm_objdump() -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("LLVM_OBJDUMP") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Ok(p);
        }
    }

    let rustc_bin = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let sysroot_out = Command::new(&rustc_bin)
        .arg("--print")
        .arg("sysroot")
        .output()
        .map_err(|e| format!("failed to run rustc --print sysroot: {e}"))?;
    let sysroot = String::from_utf8_lossy(&sysroot_out.stdout)
        .trim()
        .to_string();

    let vv_out = Command::new(&rustc_bin)
        .arg("-vV")
        .output()
        .map_err(|e| format!("failed to run rustc -vV: {e}"))?;
    let vv_str = String::from_utf8_lossy(&vv_out.stdout);
    let host_triple = vv_str
        .lines()
        .find_map(|l| l.strip_prefix("host:").map(str::trim))
        .unwrap_or("x86_64-unknown-linux-gnu");

    let sysroot_candidate = Path::new(&sysroot)
        .join("lib")
        .join("rustlib")
        .join(host_triple)
        .join("bin")
        .join("llvm-objdump");
    if sysroot_candidate.is_file() {
        return Ok(sysroot_candidate);
    }

    if let Ok(ndk) = std::env::var("ANDROID_NDK_HOME") {
        let prebuilt = Path::new(&ndk)
            .join("toolchains")
            .join("llvm")
            .join("prebuilt");
        if prebuilt.is_dir()
            && let Ok(entries) = fs::read_dir(&prebuilt)
        {
            for entry in entries.filter_map(Result::ok) {
                let cand = entry.path().join("bin").join("llvm-objdump");
                if cand.is_file() {
                    return Ok(cand);
                }
            }
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join("llvm-objdump");
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }

    Err(
        "multi-target llvm-objdump not found (install rustup component `llvm-tools-preview`)"
            .to_string(),
    )
}

fn find_rlib_in_release_dir(release_dir: &Path) -> Option<PathBuf> {
    let direct = release_dir.join("libcore_sim.rlib");
    if direct.is_file() {
        return Some(direct);
    }
    let deps_dir = release_dir.join("deps");
    if deps_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&deps_dir)
    {
        let mut matches: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                name.starts_with("libcore_sim") && name.ends_with(".rlib")
            })
            .collect();
        matches.sort();
        if let Some(first) = matches.into_iter().next() {
            return Some(first);
        }
    }
    None
}

fn ensure_and_find_core_sim_rlib(workspace_root: &Path, triple: &str) -> Result<PathBuf, String> {
    let target_release = workspace_root.join("target").join(triple).join("release");
    if let Some(found) = find_rlib_in_release_dir(&target_release) {
        return Ok(found);
    }

    let cargo_bin = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(cargo_bin)
        .args(["build", "--release", "-p", "core_sim", "--target", triple])
        .current_dir(workspace_root)
        .status()
        .map_err(|e| format!("failed to build core_sim for {triple}: {e}"))?;
    if !status.success() {
        return Err(format!(
            "cargo build --release -p core_sim --target {triple} failed"
        ));
    }

    find_rlib_in_release_dir(&target_release).ok_or_else(|| {
        format!(
            "libcore_sim*.rlib not found under {}",
            target_release.display()
        )
    })
}

/// Extracts `.o` ELF members from a standard Unix `!<arch>\n` `.rlib` archive in 100% safe Rust,
/// skipping `lib.rmeta` and symbol tables so `llvm-objdump -d` disassembles cleanly across all LLVM versions.
fn extract_ar_object_members(rlib_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if rlib_bytes.len() < 8 || &rlib_bytes[0..8] != b"!<arch>\n" {
        return Err("invalid .rlib archive header (expected !<arch>\\n)".to_string());
    }

    let mut pos: usize = 8;
    let mut gnu_strtab: Option<&[u8]> = None;
    let mut objects = Vec::new();

    while pos + 60 <= rlib_bytes.len() {
        let hdr = &rlib_bytes[pos..pos + 60];
        if &hdr[58..60] != b"`\n" {
            return Err(format!(
                "corrupt ar member header magic at byte offset {pos}"
            ));
        }

        let name_field = std::str::from_utf8(&hdr[0..16])
            .map_err(|e| format!("invalid UTF-8 in ar name field: {e}"))?
            .trim_end_matches(' ');
        let size_str = std::str::from_utf8(&hdr[48..58])
            .map_err(|e| format!("invalid UTF-8 in ar size field: {e}"))?
            .trim();
        let member_size: usize = size_str
            .parse()
            .map_err(|e| format!("invalid ar member size '{size_str}': {e}"))?;

        let data_start = pos + 60;
        let data_end = data_start
            .checked_add(member_size)
            .ok_or_else(|| "ar member size overflow".to_string())?;
        if data_end > rlib_bytes.len() {
            return Err("truncated ar member payload in .rlib".to_string());
        }

        let mut payload = &rlib_bytes[data_start..data_end];
        let resolved_name: String;

        if name_field == "//" {
            gnu_strtab = Some(payload);
            resolved_name = "//".to_string();
        } else if let Some(bsd_len_str) = name_field.strip_prefix("#1/") {
            let name_len: usize = bsd_len_str
                .parse()
                .map_err(|e| format!("invalid BSD ar extended length: {e}"))?;
            if name_len > payload.len() {
                return Err("BSD ar extended filename exceeds member size".to_string());
            }
            let raw_name = &payload[0..name_len];
            let nul_trimmed = raw_name
                .iter()
                .position(|&b| b == 0)
                .map_or(raw_name, |idx| &raw_name[..idx]);
            resolved_name = String::from_utf8_lossy(nul_trimmed).to_string();
            payload = &payload[name_len..];
        } else if let Some(off_str) = name_field.strip_prefix('/')
            && !off_str.is_empty()
            && off_str.bytes().all(|b| b.is_ascii_digit())
        {
            let off: usize = off_str
                .parse()
                .map_err(|e| format!("invalid GNU ar strtab offset: {e}"))?;
            if let Some(tab) = gnu_strtab
                && off < tab.len()
            {
                let rest = &tab[off..];
                let end = rest
                    .iter()
                    .position(|&b| b == b'\n' || b == 0)
                    .unwrap_or(rest.len());
                resolved_name = String::from_utf8_lossy(&rest[..end])
                    .trim_end_matches('/')
                    .to_string();
            } else {
                resolved_name = name_field.to_string();
            }
        } else {
            resolved_name = name_field.trim_end_matches('/').to_string();
        }

        if resolved_name.ends_with(".o") && payload.starts_with(b"\x7FELF") {
            objects.push((resolved_name, payload.to_vec()));
        }

        // Archive members are 2-byte aligned
        pos = data_end + (member_size & 1);
    }

    Ok(objects)
}

fn audit_rlib_with_llvm_objdump(
    workspace_root: &Path,
    objdump_bin: &Path,
    triple: &str,
    arch: TargetArch,
    rlib_path: &Path,
) -> Result<DisasmAuditSummary, String> {
    let rlib_bytes =
        fs::read(rlib_path).map_err(|e| format!("failed to read {}: {e}", rlib_path.display()))?;
    let objects = extract_ar_object_members(&rlib_bytes)?;

    let scratch_dir = workspace_root
        .join("target")
        .join("zero_fp_audit_tmp")
        .join(triple);
    fs::create_dir_all(&scratch_dir)
        .map_err(|e| format!("failed to create {}: {e}", scratch_dir.display()))?;

    let mut total_insns: u64 = 0;
    let mut violations: Vec<String> = Vec::new();

    for (idx, (member_name, obj_bytes)) in objects.iter().enumerate() {
        let safe_file = scratch_dir.join(format!("member_{idx}.o"));
        fs::write(&safe_file, obj_bytes)
            .map_err(|e| format!("failed to write temp object {}: {e}", safe_file.display()))?;

        let out = Command::new(objdump_bin)
            .args(["-d", "--no-show-raw-insn"])
            .arg(&safe_file)
            .output()
            .map_err(|e| format!("failed to execute {}: {e}", objdump_bin.display()))?;

        let _ = fs::remove_file(&safe_file);

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "llvm-objdump -d failed on {member_name} ({triple}): {stderr}"
            ));
        }

        let disasm = String::from_utf8_lossy(&out.stdout);
        let (insns, member_violations) = audit_disassembly_text(&disasm, arch, member_name);
        total_insns += insns;
        violations.extend(member_violations);
    }

    Ok(DisasmAuditSummary {
        target_triple: triple.to_string(),
        object_members_inspected: objects.len() as u32,
        disassembled_instructions: total_insns,
        fp_violations: violations,
    })
}

pub fn audit_disassembly_text(
    disasm: &str,
    arch: TargetArch,
    member_label: &str,
) -> (u64, Vec<String>) {
    let mut insns: u64 = 0;
    let mut violations = Vec::new();
    let mut current_sym = String::from("<unknown>");

    for line in disasm.lines() {
        let trimmed = line.trim();
        if trimmed.ends_with(">:")
            && let Some(lt_idx) = trimmed.find('<')
        {
            current_sym = trimmed[lt_idx..trimmed.len() - 1].to_string();
            continue;
        }

        // Disassembled instruction lines have format `<hex_addr>:\t<mnemonic>...`
        let Some((addr_part, rest)) = trimmed.split_once(':') else {
            continue;
        };
        if addr_part.is_empty() || !addr_part.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }

        let inst_body = rest.trim();
        if inst_body.is_empty() {
            continue;
        }

        let mut tokens = inst_body.split_whitespace();
        let Some(first_tok) = tokens.next() else {
            continue;
        };
        // Skip optional x86 prefixes (`lock`, `rep`, `repz`, `repnz`, `data16`, `cs`, `ds`)
        let mnemonic_raw = if matches!(
            first_tok,
            "lock" | "rep" | "repe" | "repz" | "repne" | "repnz" | "data16"
        ) {
            tokens.next().unwrap_or(first_tok)
        } else {
            first_tok
        };

        if mnemonic_raw.starts_with('.') {
            // `.word` / `.byte` data directives inside code sections are not CPU instructions
            continue;
        }

        let mnemonic = mnemonic_raw.to_ascii_lowercase();
        insns += 1;

        let is_fp = match arch {
            TargetArch::X86_64 => is_x86_64_fp_math_mnemonic(&mnemonic),
            TargetArch::Aarch64 => is_aarch64_fp_math_mnemonic(&mnemonic),
        };

        if is_fp {
            violations.push(format!(
                "{member_label} {current_sym} @ 0x{addr_part}: `{inst_body}`"
            ));
        }
    }

    (insns, violations)
}

pub fn is_x86_64_fp_math_mnemonic(m: &str) -> bool {
    // Allow pure bitwise/byte vector block-copy & zeroing ops used by LLVM for integer memcpy/memset
    if matches!(
        m,
        "movups"
            | "vmovups"
            | "movaps"
            | "vmovaps"
            | "movdqu"
            | "vmovdqu"
            | "movdqa"
            | "vmovdqa"
            | "movq"
            | "vmovq"
            | "movd"
            | "vmovd"
            | "movhlps"
            | "movlhps"
            | "xorps"
            | "vxorps"
            | "xorpd"
            | "vxorpd"
            | "pxor"
            | "vpxor"
    ) {
        return false;
    }

    // x87 floating-point instructions
    if matches!(
        m,
        "fadd"
            | "faddp"
            | "fiadd"
            | "fsub"
            | "fsubp"
            | "fsubr"
            | "fsubrp"
            | "fisub"
            | "fisubr"
            | "fmul"
            | "fmulp"
            | "fimul"
            | "fdiv"
            | "fdivp"
            | "fdivr"
            | "fdivrp"
            | "fidiv"
            | "fidivr"
            | "fsqrt"
            | "fsin"
            | "fcos"
            | "fsincos"
            | "fpatan"
            | "fptan"
            | "fcom"
            | "fcomp"
            | "fcompp"
            | "fcomi"
            | "fcomip"
            | "fucom"
            | "fucomp"
            | "fucompp"
            | "fucomi"
            | "fucomip"
            | "ficom"
            | "ficomp"
            | "fld"
            | "fld1"
            | "fldz"
            | "fild"
            | "fst"
            | "fstp"
            | "fist"
            | "fistp"
            | "fisttp"
            | "fchs"
            | "fabs"
            | "frndint"
            | "fscale"
    ) {
        return true;
    }

    let core_m = m.strip_prefix('v').unwrap_or(m);

    // SSE/AVX scalar & packed single/double arithmetic, min/max, sqrt, rcp
    for suffix in ["ss", "sd", "ps", "pd"] {
        if let Some(stem) = core_m.strip_suffix(suffix) {
            if matches!(
                stem,
                "add"
                    | "sub"
                    | "mul"
                    | "div"
                    | "sqrt"
                    | "rsqrt"
                    | "rcp"
                    | "min"
                    | "max"
                    | "hadd"
                    | "hsub"
                    | "addsub"
                    | "dp"
                    | "round"
            ) {
                return true;
            }
            if stem.starts_with("cmp")
                || stem.starts_with("fmadd")
                || stem.starts_with("fmsub")
                || stem.starts_with("fnmadd")
                || stem.starts_with("fnmsub")
            {
                return true;
            }
        }
    }

    // Scalar FP comparisons & float<->int / float<->float conversions
    if matches!(core_m, "ucomiss" | "ucomisd" | "comiss" | "comisd") {
        return true;
    }
    if core_m.starts_with("cvt") {
        return true;
    }

    false
}

pub fn is_aarch64_fp_math_mnemonic(m: &str) -> bool {
    // Strip optional `.2s`/`.4s`/`.2d` suffix if ever attached to mnemonic
    let base = m.split('.').next().unwrap_or(m);

    if matches!(base, "scvtf" | "ucvtf") {
        return true;
    }

    for prefix in [
        "fadd", "fsub", "fmul", "fnmul", "fdiv", "fsqrt", "fmadd", "fmsub", "fnmadd", "fnmsub",
        "fmla", "fmls", "fmlal", "fmlsl", "fneg", "fabs", "fmin", "fmax", "fcmp", "fccmp", "fcmeq",
        "fcmge", "fcmgt", "fcmle", "fcmlt", "facge", "facgt", "fcsel", "fcvt", "frint", "frecp",
        "frsqrt",
    ] {
        if base.starts_with(prefix) {
            return true;
        }
    }

    false
}

fn run_self_tests() -> Result<String, String> {
    let clean_x86 = "\
0000000000000000 <_ZN8core_sim4math7fixed647Fixed643mul17h1234E>:
       0:\t48 89 f8\tmovq\t%rdi, %rax
       3:\t0f 57 c0\txorps\t%xmm0, %xmm0
       6:\t0f 11 07\tmovups\t%xmm0, (%rdi)
       9:\tc3\tretq
";
    let (cnt_x86, viol_x86) = audit_disassembly_text(clean_x86, TargetArch::X86_64, "test_x86.o");
    if cnt_x86 != 4 || !viol_x86.is_empty() {
        return Err(format!(
            "clean x86 disassembly self-test failed: cnt={cnt_x86}, viol={viol_x86:?}"
        ));
    }

    let clean_arm = "\
0000000000000000 <_ZN8core_sim4math7fixed647Fixed643mul17h1234E>:
       0:\t4f000400\tmovi\tv0.2d, #0000000000000000
       4:\ta9007bfd\tstp\tx29, x30, [sp]
       8:\t9ba17c00\tumull\tx0, w0, w1
       c:\td65f03c0\tret
";
    let (cnt_arm, viol_arm) = audit_disassembly_text(clean_arm, TargetArch::Aarch64, "test_arm.o");
    if cnt_arm != 4 || !viol_arm.is_empty() {
        return Err(format!(
            "clean aarch64 disassembly self-test failed: cnt={cnt_arm}, viol={viol_arm:?}"
        ));
    }

    for bad_x86 in [
        "addss %xmm1, %xmm0",
        "vmulsd %xmm2, %xmm1, %xmm0",
        "cvtsi2sdq %rax, %xmm0",
        "ucomiss %xmm1, %xmm0",
        "faddp %st(1)",
    ] {
        let snippet = format!("0000000000000000 <bad_fn>:\n  0:\t{bad_x86}\n");
        let (_, v) = audit_disassembly_text(&snippet, TargetArch::X86_64, "bad_x86.o");
        if v.is_empty() {
            return Err(format!("x86_64 FP probe `{bad_x86}` was NOT rejected!"));
        }
    }

    for bad_arm in [
        "fadd d0, d0, d1",
        "fmul s0, s1, s2",
        "scvtf d0, x0",
        "fcmp d0, d1",
        "fcvtzs x0, d0",
    ] {
        let snippet = format!("0000000000000000 <bad_fn>:\n  0:\t{bad_arm}\n");
        let (_, v) = audit_disassembly_text(&snippet, TargetArch::Aarch64, "bad_arm.o");
        if v.is_empty() {
            return Err(format!("aarch64 FP probe `{bad_arm}` was NOT rejected!"));
        }
    }

    Ok(
        "all 10 x86_64/aarch64 FP disassembly falsification probes deterministically rejected"
            .to_string(),
    )
}
