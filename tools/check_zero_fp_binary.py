#!/usr/bin/env python3
"""
IRON HORIZON: TACTICAL COMMAND (v4.1) — Binary Zero-FP Audit (Part 2 of 3-Part Zero-FP Gate)

Disassembles a static archive (e.g. build/libcore_sim.a) using objdump or llvm-objdump,
verifies total_instructions > 0, and proves strictly 0 floating-point / x87 / SSE / AVX /
arm64 FP / NEON instructions exist anywhere in core_sim object code.
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import List, Tuple

# Matches GNU objdump & llvm-objdump instruction lines:
# GNU objdump x86_64:   "   14:   48 89 e5                mov    %rsp,%rbp"
# llvm-objdump x86_64:  "      14: 48 89 e5                      movq    %rsp, %rbp"
# GNU objdump aarch64:  "   14:   a9bf7bfd        stp     x29, x30, [sp, #-16]!"
INSN_LINE_RE = re.compile(r"^\s*[0-9a-fA-F]+:\s+(?:[0-9a-fA-F]{2,8}\s+)+([a-zA-Z][a-zA-Z0-9._]*)\b(.*)$")

# x86_64 FP / x87 / SSE / AVX registers and mnemonics
X86_FP_REG_RE = re.compile(r"(?:%|\b)(?:xmm\d+|ymm\d+|zmm\d+|mm\d+|st(?:\(\d+\))?)\b", re.IGNORECASE)
X86_FP_MNEMONIC_RE = re.compile(
    r"^(?:"
    r"f(?:add|sub|subr|mul|div|divr|ld|st|stp|com|comp|compp|comi|comip|ucom|ucomp|ucompp|ucomi|ucomip|"
    r"sqrt|sin|cos|sincos|ptan|patan|chs|abs|ild|ist|istp|isttp|xch|nstcw|stcw|ldcw|nstsw|stsw|nstenv|"
    r"ninit|init|nclex|clex|scale|prem|prem1|rndint|2xm1|yl2x|yl2xp1|decstp|incstp|free|nop|cmov\w*)|"
    r"v?(?:mov|add|sub|mul|div|sqrt|rsqrt|rcp|min|max|cmp|ucomi|comi|cvt|cvtt|and|andn|or|xor|shuf|unpck|"
    r"pack|punpck|padd|psub|pmul|pxor|por|pand|pshuf|psll|psrl|psra|pcmpeq|pcmpgt|pmov|pinsr|pextr|hadd|hsub|"
    r"dp|round|blend|insert|extract|broadcast|gather|scatter|fmadd|fmsub|fnmadd|fnmsub)"
    r"(?:ss|sd|ps|pd|dqa|dqu|q|d|w|b|ups|aps|upd|apd|hlps|lhps|hps|lps|hpd|lpd|ntps|ntpd|ntdq|mskps|mskpd)?$|"
    r"ldmxcsr|stmxcsr|vldmxcsr|vstmxcsr|emms|femms|fxsave|fxrstor|vzeroupper|vzeroall"
    r")$",
    re.IGNORECASE,
)

# Restrict x86 mnemonic check to avoid false positives on integer instructions like mov/add/sub/mul/div/or/xor/and/cmp
X86_SAFE_GPR_MNEMONICS = {
    "mov", "movb", "movw", "movl", "movq", "movabs", "movabsq",
    "movzb", "movzbl", "movzbq", "movzw", "movzwl", "movzwq", "movzx",
    "movsb", "movsbl", "movsbq", "movsw", "movswl", "movswq", "movsl", "movslq", "movsx", "movsxd",
    "add", "addb", "addw", "addl", "addq",
    "sub", "subb", "subw", "subl", "subq",
    "mul", "mulb", "mulw", "mull", "mulq", "mulx",
    "div", "divb", "divw", "divl", "divq",
    "and", "andb", "andw", "andl", "andq", "andn",
    "or", "orb", "orw", "orl", "orq",
    "xor", "xorb", "xorw", "xorl", "xorq",
    "cmp", "cmpb", "cmpw", "cmpl", "cmpq", "cmpxchg", "cmpxchg8b", "cmpxchg16b",
}

# ARM64 / AArch64 FP & NEON registers and mnemonics
ARM64_FP_REG_RE = re.compile(r"\b(?:[vqdsh](?:[0-9]|[12][0-9]|3[01]))(?:\.\w+)?\b", re.IGNORECASE)
ARM64_FP_MNEMONIC_RE = re.compile(
    r"^(?:f(?:add|sub|mul|div|madd|msub|nmadd|nmsub|nmul|cvt\w*|mov|cmp|cmpe|ccmp|ccmpe|csel|"
    r"sqrt|abs|neg|max\w*|min\w*|rint\w*|recpe|recps|recpx|rsqrte|rsqrts|mla|mls|cmge|cmgt|cmeq|cmlt|cmle|acge|acgt)|"
    r"scvtf|ucvtf|fcvtzs|fcvtzu|ins|umov|smov|dup|tbl|tbx|zip1|zip2|uzp1|uzp2|trn1|trn2|ext|"
    r"ld1|ld2|ld3|ld4|st1|st2|st3|st4|cnt|addv|saddlv|uaddlv)$",
    re.IGNORECASE,
)


def find_objdump(override: str | None) -> str:
    if override:
        if shutil.which(override):
            return override
        raise FileNotFoundError(f"Requested objdump tool not found: {override}")
    for candidate in ("llvm-objdump", "objdump"):
        found = shutil.which(candidate)
        if found:
            return found
    raise FileNotFoundError("Neither llvm-objdump nor objdump found in PATH")


def audit_archive(archive_path: Path, objdump_bin: str) -> Tuple[int, int, List[str]]:
    if not archive_path.is_file():
        raise FileNotFoundError(f"Archive not found: {archive_path}")

    proc = subprocess.run(
        [objdump_bin, "-d", str(archive_path)],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"{objdump_bin} failed ({proc.returncode}): {proc.stderr.strip()}")

    is_arm64 = False
    current_obj = "<unknown>"
    total_insns = 0
    obj_files = 0
    violations: List[str] = []

    for line in proc.stdout.splitlines():
        if "file format" in line:
            obj_files += 1
            current_obj = line.strip()
            lower = line.lower()
            if "aarch64" in lower or "arm64" in lower:
                is_arm64 = True
            elif "x86-64" in lower or "x86_64" in lower or "i386" in lower:
                is_arm64 = False
            continue

        m = INSN_LINE_RE.match(line)
        if not m:
            continue

        total_insns += 1
        mnemonic = m.group(1).lower()
        operands = m.group(2)

        if is_arm64:
            if ARM64_FP_MNEMONIC_RE.match(mnemonic) or ARM64_FP_REG_RE.search(operands):
                violations.append(f"{current_obj} | {line.strip()}")
        else:
            if X86_FP_REG_RE.search(operands):
                violations.append(f"{current_obj} | {line.strip()}")
            elif mnemonic not in X86_SAFE_GPR_MNEMONICS and X86_FP_MNEMONIC_RE.match(mnemonic):
                violations.append(f"{current_obj} | {line.strip()}")

    return obj_files, total_insns, violations


def main() -> int:
    parser = argparse.ArgumentParser(description="IRON HORIZON v4.1 Zero-FP Binary Audit")
    parser.add_argument("archive", type=Path, help="Path to static library (e.g. build/libcore_sim.a)")
    parser.add_argument("--objdump", default=None, help="Specific objdump/llvm-objdump executable")
    args = parser.parse_args()

    try:
        objdump_bin = find_objdump(args.objdump)
        obj_files, total_insns, violations = audit_archive(args.archive, objdump_bin)
    except Exception as exc:
        print(f"[FAIL] Zero-FP binary audit error: {exc}", file=sys.stderr)
        return 1

    if total_insns == 0:
        print(
            f"[FAIL] Zero-FP binary audit vacuously disassembled 0 instructions from {args.archive}!",
            file=sys.stderr,
        )
        return 1

    if violations:
        print(
            f"[FAIL] Zero-FP binary audit detected {len(violations)} floating-point/SIMD "
            f"instruction(s) in {args.archive}:",
            file=sys.stderr,
        )
        for v in violations[:30]:
            print(f"  {v}", file=sys.stderr)
        return 1

    print(
        f"[OK] Zero-FP binary audit passed ({objdump_bin}): "
        f"{args.archive} -> {obj_files} object(s), {total_insns} instructions disassembled, "
        f"0 FP/x87/SSE/AVX/NEON instructions."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
