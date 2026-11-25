#!/usr/bin/env python3
"""IRON HORIZON: TACTICAL COMMAND — Pure-Integer JSON Ruleset Validator.

Validates that every JSON file under the supplied paths contains ONLY pure
integers (no floating-point literals, no scientific notation such as 1e3),
valid UTF-8, and no duplicate object keys.
"""

from __future__ import annotations

import json
import pathlib
import re
import sys
from typing import Any

# Matches JSON string literals OR numeric tokens with decimal point or exponent.
_STRING_OR_BAD_NUMBER_RE = re.compile(
    r'"(?:\\.|[^"\\])*"'
    r'|(?P<bad_num>-?(?:0|[1-9]\d*)(?:\.\d+(?:[eE][+-]?\d+)?|[eE][+-]?\d+))'
)


def _reject_float(val: str) -> Any:
    raise ValueError(f"Floating-point or scientific-notation token forbidden: {val!r}")


def _check_unique_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    obj: dict[str, Any] = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"Duplicate JSON object key: {key!r}")
        obj[key] = value
    return obj


def _check_int64_bounds(node: Any, path: str = "$") -> None:
    if isinstance(node, bool) or node is None or isinstance(node, str):
        return
    if isinstance(node, int):
        if node < -(1 << 63) or node > (1 << 63) - 1:
            raise ValueError(f"Integer out of signed 64-bit bounds at {path}: {node}")
        return
    if isinstance(node, float):
        raise ValueError(f"Float value encountered at {path}: {node!r}")
    if isinstance(node, list):
        for idx, item in enumerate(node):
            _check_int64_bounds(item, f"{path}[{idx}]")
        return
    if isinstance(node, dict):
        for key, val in node.items():
            _check_int64_bounds(val, f"{path}.{key}")
        return
    raise ValueError(f"Unsupported JSON node type at {path}: {type(node).__name__}")


def validate_json_text(text: str, source_name: str = "<input>") -> Any:
    for match in _STRING_OR_BAD_NUMBER_RE.finditer(text):
        bad = match.group("bad_num")
        if bad is not None:
            line = text.count("\n", 0, match.start()) + 1
            raise ValueError(
                f"{source_name}:{line}: forbidden floating-point/exponent literal {bad!r}"
            )
    data = json.loads(
        text,
        parse_float=_reject_float,
        object_pairs_hook=_check_unique_keys,
    )
    _check_int64_bounds(data)
    return data


def validate_file(file_path: pathlib.Path) -> None:
    raw = file_path.read_text(encoding="utf-8")
    validate_json_text(raw, str(file_path))


def collect_json_files(targets: list[str]) -> list[pathlib.Path]:
    files: list[pathlib.Path] = []
    for raw_target in targets:
        p = pathlib.Path(raw_target)
        if not p.exists():
            raise FileNotFoundError(f"Path does not exist: {raw_target}")
        if p.is_file():
            if p.suffix == ".json":
                files.append(p)
        else:
            for candidate in sorted(p.rglob("*.json")):
                if candidate.is_file():
                    files.append(candidate)
    return files


def main(argv: list[str]) -> int:
    targets = argv[1:]
    if not targets:
        default_dir = pathlib.Path("data")
        if default_dir.exists():
            targets = [str(default_dir)]
        else:
            print("[validate_ruleset] No data/ ruleset files present yet (M01 clean pass).")
            return 0

    try:
        files = collect_json_files(targets)
    except FileNotFoundError as exc:
        print(f"[validate_ruleset] ERROR: {exc}", file=sys.stderr)
        return 1

    if not files:
        print(f"[validate_ruleset] No .json files found under {targets} (clean pass).")
        return 0

    errors = 0
    for f in files:
        try:
            validate_file(f)
            print(f"[OK]   {f}")
        except Exception as exc:  # noqa: BLE001
            print(f"[FAIL] {f}: {exc}", file=sys.stderr)
            errors += 1

    if errors > 0:
        print(f"[validate_ruleset] FAILED with {errors} error(s).", file=sys.stderr)
        return 1

    print(f"[validate_ruleset] PASSED ({len(files)} JSON file(s) validated as pure integer).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
