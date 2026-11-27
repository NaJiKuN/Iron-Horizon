#!/usr/bin/env python3
"""
IRON HORIZON: TACTICAL COMMAND (v4.1) — Scoped clang-tidy Gate (Part 3 of 3-Part Zero-FP Gate)

Runs clang-tidy with --warnings-as-errors='*' over all C++ sources in core_sim/src/.
Creates a temporary compilation database copy stripping ONLY '-mgeneral-regs-only' so
Clang's AST frontend can parse libstdc++'s uninstantiated <limits>/<bits/std_abs.h>
long double declarations while core_sim itself remains strictly compiled with
-mgeneral-regs-only and verified by tools/check_zero_fp_binary.py.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path


def main() -> int:
    parser = argparse.ArgumentParser(description="Run scoped clang-tidy -Werror over core_sim/")
    parser.add_argument("build_dir", type=Path, nargs="?", default=Path("build"))
    parser.add_argument("--src-dir", type=Path, default=Path("core_sim/src"))
    args = parser.parse_args()

    cc_path = args.build_dir / "compile_commands.json"
    if not cc_path.is_file():
        print(f"[FAIL] compile_commands.json not found at {cc_path}", file=sys.stderr)
        return 1

    cpp_files = sorted(str(p) for p in args.src_dir.rglob("*.cpp"))
    if not cpp_files:
        print(f"[FAIL] No .cpp files found under {args.src_dir}", file=sys.stderr)
        return 1

    entries = json.loads(cc_path.read_text(encoding="utf-8"))
    for entry in entries:
        if "command" in entry:
            entry["command"] = entry["command"].replace(" -mgeneral-regs-only", "")
        if "arguments" in entry:
            entry["arguments"] = [a for a in entry["arguments"] if a != "-mgeneral-regs-only"]

    with tempfile.TemporaryDirectory(prefix="iron_horizon_tidy_") as tmpdir:
        tmp_cc = Path(tmpdir) / "compile_commands.json"
        tmp_cc.write_text(json.dumps(entries, indent=2), encoding="utf-8")

        cmd = [
            "clang-tidy",
            "-p",
            tmpdir,
            "--warnings-as-errors=*",
            *cpp_files,
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.stdout:
            print(proc.stdout, end="")
        if proc.returncode != 0:
            if proc.stderr:
                print(proc.stderr, end="", file=sys.stderr)
            print(
                f"[FAIL] clang-tidy -Werror failed on {len(cpp_files)} core_sim translation unit(s).",
                file=sys.stderr,
            )
            return proc.returncode

    print(f"[OK] clang-tidy -Werror passed: {len(cpp_files)} core_sim translation unit(s), 0 errors.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
