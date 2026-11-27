#!/usr/bin/env python3
"""
IRON HORIZON: TACTICAL COMMAND (v4.1) — Determinism AST & Token Gate (Part 1 of 3-Part Zero-FP Gate)

Scans C/C++ files under core_sim/(include|src)/ (excluding third_party/) after lexically
stripping C/C++ comments and string/character literals, failing non-zero on ANY:
  - float / double / long double / _Float* / float_t / double_t
  - Floating-point literals (1.5, .5, 5., 1.0f, 1e3, 0x1p2)
  - <cmath>, <math.h>, <cfloat>, <float.h>, <cfenv>, <fenv.h>
  - std::unordered_map, std::unordered_set (and multi* variants / headers)
  - std::rand, std::srand, rand(, srand(, std::random_device
  - std::chrono, <chrono>, <ctime>, <time.h>
  - Pointer-address sorting / pointer-ordered std::less<T*> / std::hash<T*>
  - Godot headers leaking into core_sim/
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, List, Tuple

CPP_EXTENSIONS = {".h", ".hpp", ".hh", ".hxx", ".c", ".cc", ".cpp", ".cxx", ".ipp", ".inl"}


@dataclass(frozen=True)
class Violation:
    file_path: str
    line: int
    rule: str
    snippet: str


def strip_comments_and_strings(source: str) -> str:
    """
    Strip C/C++ line comments, block comments, string literals (including raw strings),
    and char literals while preserving exact line counts (newlines kept intact).
    Preprocessor #include <...> / "..." headers are preserved for include checking.
    """
    out: List[str] = []
    n = len(source)
    i = 0

    def is_include_line(pos: int) -> bool:
        line_start = source.rfind("\n", 0, pos) + 1
        prefix = source[line_start:pos].lstrip()
        return bool(re.match(r"^#\s*include\b", prefix))

    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""

        # Line comment //
        if ch == "/" and nxt == "/":
            i += 2
            while i < n and source[i] != "\n":
                i += 1
            continue

        # Block comment /* ... */
        if ch == "/" and nxt == "*":
            i += 2
            while i < n:
                if source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                    i += 2
                    break
                if source[i] == "\n":
                    out.append("\n")
                i += 1
            out.append(" ")
            continue

        # Raw string literal R"delim(...)delim" (also u8R, uR, UR, LR)
        if ch == "R" and nxt == '"' and (i == 0 or not (source[i - 1].isalnum() or source[i - 1] == "_")):
            # Check raw string delimiter
            j = i + 2
            while j < n and source[j] not in ("(", "\\", "\n", " ", "\t"):
                j += 1
            if j < n and source[j] == "(":
                delim = source[i + 2 : j]
                end_marker = ")" + delim + '"'
                k = j + 1
                end_pos = source.find(end_marker, k)
                if end_pos == -1:
                    end_pos = n
                else:
                    end_pos += len(end_marker)
                # Preserve newlines
                newlines = source[i:end_pos].count("\n")
                out.append('""' + ("\n" * newlines))
                i = end_pos
                continue

        # String literal "..."
        if ch == '"':
            if is_include_line(i):
                # Keep #include "..." header path intact so forbidden header checks see it
                j = i + 1
                while j < n and source[j] != '"' and source[j] != "\n":
                    j += 1
                if j < n and source[j] == '"':
                    j += 1
                out.append(source[i:j])
                i = j
                continue
            j = i + 1
            newlines = 0
            while j < n:
                if source[j] == "\\" and j + 1 < n:
                    if source[j + 1] == "\n":
                        newlines += 1
                    j += 2
                    continue
                if source[j] == '"':
                    j += 1
                    break
                if source[j] == "\n":
                    newlines += 1
                j += 1
            out.append('""' + ("\n" * newlines))
            i = j
            continue

        # Character literal '...' (do NOT confuse C++14 digit separator 1'000 with char literal!)
        if ch == "'":
            prev = source[i - 1] if i > 0 else ""
            if prev.isalnum():
                # Digit separator inside numeric literal; skip the separator so numeric regex sees contiguous digits
                i += 1
                continue
            j = i + 1
            while j < n:
                if source[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if source[j] == "'":
                    j += 1
                    break
                if source[j] == "\n":
                    out.append("\n")
                    j += 1
                    break
                j += 1
            out.append("''")
            i = j
            continue

        out.append(ch)
        i += 1

    return "".join(out)


# Compiled rule definitions: (rule_name, regex)
LINE_RULES: List[Tuple[str, re.Pattern[str]]] = [
    (
        "FORBIDDEN_FLOAT_TYPE",
        re.compile(
            r"\b(?:float|double|float_t|double_t|_Float16|_Float32|_Float64|_Float128|__float128)\b"
        ),
    ),
    (
        "FORBIDDEN_HEX_FLOAT_LITERAL",
        re.compile(r"\b0[xX][0-9a-fA-F]+(?:\.[0-9a-fA-F]*)?[pP][+-]?\d+[fFlL]?\b"),
    ),
    (
        "FORBIDDEN_DECIMAL_FLOAT_LITERAL",
        re.compile(r"(?<![\w.])(?:\d+\.\d*(?:[eE][+-]?\d+)?|\.\d+(?:[eE][+-]?\d+)?)[fFlL]?(?![\w])"),
    ),
    (
        "FORBIDDEN_SCIENTIFIC_LITERAL",
        re.compile(r"(?<![\w.])\d+[eE][+-]?\d+[fFlL]?(?![\w])"),
    ),
    (
        "FORBIDDEN_FLOAT_SUFFIX_LITERAL",
        re.compile(r"(?<![\w.xX0-9a-fA-F])\d+[fF]\b"),
    ),
    (
        "FORBIDDEN_MATH_HEADER",
        re.compile(r'#\s*include\s*[<"](?:cmath|math\.h|cfloat|float\.h|cfenv|fenv\.h)[>"]'),
    ),
    (
        "FORBIDDEN_UNORDERED_CONTAINER",
        re.compile(
            r'#\s*include\s*[<"](?:unordered_map|unordered_set)[>"]'
            r"|\b(?:std::)?unordered_(?:multi)?(?:map|set)\b"
        ),
    ),
    (
        "FORBIDDEN_NON_DETERMINISTIC_PRNG",
        re.compile(
            r"\b(?:std::)?(?:rand|srand|random_device)\s*\("
            r"|\bstd::random_device\b"
            r"|\b(?:drand48|erand48|jrand48|lrand48|mrand48|nrand48)\s*\("
        ),
    ),
    (
        "FORBIDDEN_WALL_CLOCK",
        re.compile(
            r'#\s*include\s*[<"](?:chrono|ctime|time\.h)[>"]'
            r"|\bstd::chrono\b"
            r"|\b(?:gettimeofday|clock_gettime)\s*\("
        ),
    ),
    (
        "FORBIDDEN_POINTER_ORDERING",
        re.compile(
            r"\bstd::(?:less|greater|less_equal|greater_equal|hash)\s*<[^>;]*\*[^>;]*>"
        ),
    ),
    (
        "FORBIDDEN_GODOT_HEADER_IN_CORE_SIM",
        re.compile(r'#\s*include\s*[<"](?:godot_cpp/|godot\.hpp)'),
    ),
]

# Multi-line pattern for pointer-address sorting inside std::sort / std::stable_sort
MULTILINE_POINTER_SORT_RE = re.compile(
    r"\bstd::(?:stable_)?sort\s*\([^;]*?"
    r"(?:"
    r"\[\s*[^\]]*\s*\]\s*\(\s*(?:const\s+)?[\w:]+\s*\*\s*(\w+)\s*,\s*(?:const\s+)?[\w:]+\s*\*\s*(\w+)\s*\)\s*"
    r"(?:->\s*bool\s*)?\{\s*return\s+(?:"
    r"\1\s*[<>]=?\s*\2|"
    r"\2\s*[<>]=?\s*\1|"
    r"reinterpret_cast\s*<\s*(?:std::)?(?:u?intptr_t|size_t)\s*>\s*\(\s*\1\s*\)\s*[<>]=?\s*reinterpret_cast"
    r")"
    r"|std::(?:less|greater)\s*<[^>]*\*[^>]*>"
    r")",
    re.DOTALL,
)


def scan_source(source: str, file_path: str) -> List[Violation]:
    stripped = strip_comments_and_strings(source)
    violations: List[Violation] = []

    for lineno, line in enumerate(stripped.splitlines(), start=1):
        # Skip #include <...> / "..." lines from decimal literal rule (e.g. "foo.hpp" or <math.h> handled separately)
        is_inc = bool(re.match(r"^\s*#\s*include\b", line))
        for rule_name, pattern in LINE_RULES:
            if is_inc and rule_name in (
                "FORBIDDEN_DECIMAL_FLOAT_LITERAL",
                "FORBIDDEN_FLOAT_SUFFIX_LITERAL",
                "FORBIDDEN_SCIENTIFIC_LITERAL",
            ):
                continue
            m = pattern.search(line)
            if m:
                violations.append(
                    Violation(
                        file_path=file_path,
                        line=lineno,
                        rule=rule_name,
                        snippet=line.strip(),
                    )
                )

    for m in MULTILINE_POINTER_SORT_RE.finditer(stripped):
        lineno = stripped.count("\n", 0, m.start()) + 1
        snippet = " ".join(m.group(0).split())[:120]
        violations.append(
            Violation(
                file_path=file_path,
                line=lineno,
                rule="FORBIDDEN_POINTER_ADDRESS_SORT",
                snippet=snippet,
            )
        )

    return violations


def iter_target_files(paths: Iterable[Path]) -> List[Path]:
    files: List[Path] = []
    for root in paths:
        if not root.exists():
            continue
        if root.is_file():
            if root.suffix in CPP_EXTENSIONS:
                files.append(root)
            continue
        for dirpath, dirnames, filenames in os.walk(root):
            # Prune excluded directories
            dirnames[:] = sorted(
                d
                for d in dirnames
                if d not in ("third_party", "build", ".git", ".godot", "__pycache__")
            )
            for fname in sorted(filenames):
                p = Path(dirpath) / fname
                if p.suffix in CPP_EXTENSIONS:
                    files.append(p)
    return files


def run_self_test() -> int:
    negative_cases = [
        ("float_kw", "int f() { float x = 0; return (int)x; }"),
        ("double_kw", "double g(int a) { return a; }"),
        ("long_double_kw", "long double h(int a) { return a; }"),
        ("decimal_literal", "int f() { auto x = 1.5; return 0; }"),
        ("leading_dot_literal", "int f() { auto x = .5; return 0; }"),
        ("float_suffix", "int f() { auto x = 1.0f; return 0; }"),
        ("scientific_literal", "int f() { auto x = 1e3; return 0; }"),
        ("hex_float_literal", "int f() { auto x = 0x1p4; return 0; }"),
        ("cmath_include", "#include <cmath>\nint f() { return 0; }"),
        ("unordered_map", "#include <unordered_map>\nstd::unordered_map<int, int> m;"),
        ("unordered_set", "std::unordered_set<int> s;"),
        ("std_rand", "int f() { return std::rand(); }"),
        ("std_chrono", "#include <chrono>\nauto t = std::chrono::steady_clock::now();"),
        (
            "pointer_sort",
            "void f(std::vector<int*>& v) { std::sort(v.begin(), v.end(), [](const int* a, const int* b) { return a < b; }); }",
        ),
        ("godot_leak", '#include <godot_cpp/core/class_db.hpp>\nint f() { return 0; }'),
    ]

    positive_cases = [
        (
            "comments_and_strings",
            """
            // float double 1.5 1e3 <cmath> std::unordered_map std::rand std::chrono
            /* block comment: long double 3.14159f std::unordered_set */
            #include <cstdint>
            #include "iron_horizon/math/fixed64.hpp"
            constexpr const char* kDoc = "float double 1.5 1e3 std::unordered_map";
            constexpr uint64_t kMask = 0x7FFFFFFFFFFFFFFFULL;
            constexpr int64_t kBig = 1'000'000;
            constexpr uint32_t kHex = 0x1f;
            """,
        ),
        (
            "id_sorted_pointers",
            """
            void f(std::vector<Entity*>& v) {
                std::sort(v.begin(), v.end(), [](const Entity* a, const Entity* b) {
                    return a->id < b->id;
                });
            }
            """,
        ),
    ]

    for name, src in negative_cases:
        v = scan_source(src, f"<self-test:{name}>")
        if not v:
            print(f"[SELF-TEST FAIL] Negative case '{name}' was NOT rejected!", file=sys.stderr)
            return 1

    for name, src in positive_cases:
        v = scan_source(src, f"<self-test:{name}>")
        if v:
            print(
                f"[SELF-TEST FAIL] Positive case '{name}' had false positives: {v}",
                file=sys.stderr,
            )
            return 1

    print(
        f"[OK] check_determinism_ast.py self-test passed "
        f"({len(negative_cases)} negative + {len(positive_cases)} positive cases)."
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        description="IRON HORIZON v4.1 Determinism AST & Token Gate"
    )
    parser.add_argument(
        "paths",
        nargs="*",
        default=["core_sim"],
        help="Directories or files to scan (default: core_sim)",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in negative and positive self-tests before scanning",
    )
    args = parser.parse_args()

    if args.self_test:
        rc = run_self_test()
        if rc != 0:
            return rc

    target_paths = [Path(p) for p in args.paths]
    files = iter_target_files(target_paths)
    if not files:
        if args.self_test:
            return 0
        print(f"[FAIL] No C/C++ source files found in: {args.paths}", file=sys.stderr)
        return 1

    all_violations: List[Violation] = []
    for fpath in files:
        source = fpath.read_text(encoding="utf-8")
        all_violations.extend(scan_source(source, str(fpath)))

    if all_violations:
        print(
            f"[FAIL] Determinism AST gate found {len(all_violations)} violation(s):",
            file=sys.stderr,
        )
        for v in all_violations:
            print(f"  {v.file_path}:{v.line}: [{v.rule}] {v.snippet}", file=sys.stderr)
        return 1

    print(f"[OK] Determinism AST gate passed: {len(files)} file(s) scanned, 0 violations.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
