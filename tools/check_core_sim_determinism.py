#!/usr/bin/env python3
"""IRON HORIZON: Static Determinism Guard for core_sim/.

Scans all C++ headers and sources under core_sim/ (stripping comments and
string literals) and fails if any banned non-deterministic construct appears:
float, double, <cmath>, math.h, std::unordered_map, std::unordered_set,
std::rand, std::chrono, or TODO/FIXME markers.
"""

from __future__ import annotations

import pathlib
import re
import sys

_STRIP_RE = re.compile(
    r'//[^\n]*|/\*[\s\S]*?\*/|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'',
    re.MULTILINE,
)

_BANNED_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("float keyword", re.compile(r"\bfloat\b")),
    ("double keyword", re.compile(r"\bdouble\b")),
    ("<cmath> header", re.compile(r"<\s*cmath\s*>")),
    ("<math.h> header", re.compile(r"<\s*math\.h\s*>")),
    ("std::unordered_map", re.compile(r"\bunordered_map\b")),
    ("std::unordered_set", re.compile(r"\bunordered_set\b")),
    ("std::rand", re.compile(r"\bstd::rand\b|\bsrand\b")),
    ("std::chrono", re.compile(r"\bchrono\b")),
    ("Godot header", re.compile(r"godot_cpp")),
]

_TODO_RE = re.compile(r"\b(TODO|FIXME)\b")


def scan_core_sim(root: pathlib.Path) -> int:
    if not root.exists():
        print(f"[determinism_guard] Directory missing: {root}", file=sys.stderr)
        return 1

    files = sorted(
        p for p in root.rglob("*")
        if p.is_file() and p.suffix in {".hpp", ".h", ".cpp", ".cc", ".cxx"}
    )
    if not files:
        print(f"[determinism_guard] No C++ files found under {root}", file=sys.stderr)
        return 1

    violations = 0
    for path in files:
        raw = path.read_text(encoding="utf-8")
        if _TODO_RE.search(raw):
            print(f"[FAIL] {path}: contains TODO/FIXME marker", file=sys.stderr)
            violations += 1

        # Preserve line numbers by replacing stripped spans with same count of newlines
        cleaned = _STRIP_RE.sub(lambda m: "\n" * m.group(0).count("\n"), raw)
        for label, pattern in _BANNED_PATTERNS:
            for match in pattern.finditer(cleaned):
                line_no = cleaned.count("\n", 0, match.start()) + 1
                print(
                    f"[FAIL] {path}:{line_no}: banned determinism construct ({label})",
                    file=sys.stderr,
                )
                violations += 1

    if violations > 0:
        print(f"[determinism_guard] FAILED with {violations} violation(s).", file=sys.stderr)
        return 1

    print(f"[determinism_guard] PASSED ({len(files)} core_sim files verified clean).")
    return 0


def main(argv: list[str]) -> int:
    target = pathlib.Path(argv[1]) if len(argv) > 1 else pathlib.Path("core_sim")
    return scan_core_sim(target)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
