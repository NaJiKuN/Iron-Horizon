#![forbid(unsafe_code)]

mod audio_bake;
mod check_architecture;
mod check_determinism;
mod check_zero_fp_obj;
mod gen_official_maps;
mod pack_pad;
mod pixel_bake;
mod validate_ruleset;
#[allow(dead_code)]
mod vfx_flipbook_bake;
#[allow(dead_code)]
mod vox_pipeline;

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

fn locate_workspace_root() -> Result<PathBuf, String> {
    if let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR") {
        let candidate = Path::new(&manifest_dir)
            .parent()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        if let Some(root) = candidate
            && root.join("Cargo.toml").is_file()
            && root.join("AGENTS.md").is_file()
        {
            return Ok(root);
        }
    }

    let mut cur = env::current_dir().map_err(|e| format!("failed to read current_dir: {e}"))?;
    loop {
        if cur.join("Cargo.toml").is_file() && cur.join("AGENTS.md").is_file() {
            return Ok(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    Err("unable to locate Iron Horizon workspace root (Cargo.toml + AGENTS.md)".to_string())
}

fn print_usage() {
    eprintln!(
        "Usage: cargo xtask <subcommand> [--self-test] [data_dir]\n\
         Subcommands:\n  \
           check-architecture [--self-test]\n  \
           check-determinism  [--self-test]\n  \
           check-zero-fp-obj  [--self-test]\n  \
           validate-ruleset   [--self-test] [data_dir]\n  \
           gen-official-maps  [--self-test]\n  \
           pixel-bake         [--self-test]\n  \
           audio-bake         [--self-test]\n  \
           pack-pad           [--self-test]"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(subcmd) = args.first().map(String::as_str) else {
        print_usage();
        return ExitCode::from(2);
    };

    let mut self_test = false;
    let mut target_dir_arg: Option<String> = None;
    for extra in &args[1..] {
        if extra == "--self-test" {
            self_test = true;
        } else if subcmd == "validate-ruleset"
            && !extra.starts_with('-')
            && target_dir_arg.is_none()
        {
            target_dir_arg = Some(extra.clone());
        } else {
            eprintln!("[xtask] unknown option '{extra}' for subcommand '{subcmd}'");
            print_usage();
            return ExitCode::from(2);
        }
    }

    let root = match locate_workspace_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[xtask] ERROR: {e}");
            return ExitCode::from(1);
        }
    };

    let started = Instant::now();
    let result = match subcmd {
        "check-architecture" => check_architecture::run(&root, self_test),
        "check-determinism" => check_determinism::run(&root, self_test),
        "check-zero-fp-obj" => check_zero_fp_obj::run(&root, self_test),
        "validate-ruleset" => validate_ruleset::run(&root, self_test, target_dir_arg.as_deref()),
        "gen-official-maps" => gen_official_maps::run(&root, self_test),
        "pixel-bake" => pixel_bake::run(&root, self_test),
        "audio-bake" => audio_bake::run(&root, self_test),
        "pack-pad" => pack_pad::run(&root, self_test),
        _ => {
            eprintln!("[xtask] unknown subcommand: '{subcmd}'");
            print_usage();
            return ExitCode::from(2);
        }
    };
    let elapsed = started.elapsed();

    match result {
        Ok(summary) => {
            println!(
                "[xtask:{subcmd}{}] PASS in {:.3}s — {summary}",
                if self_test { " --self-test" } else { "" },
                elapsed.as_secs_f64()
            );
            ExitCode::SUCCESS
        }
        Err(err_msg) => {
            eprintln!(
                "[xtask:{subcmd}{}] FAIL in {:.3}s:\n{err_msg}",
                if self_test { " --self-test" } else { "" },
                elapsed.as_secs_f64()
            );
            ExitCode::from(1)
        }
    }
}
