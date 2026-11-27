#!/usr/bin/env python3
"""
IRON HORIZON: TACTICAL COMMAND (v4.1) — Pure-Integer JSON Ruleset Validator

Validates JSON files under data/ (and supports --self-test for M01a) ensuring:
  - Strict RFC 8259 JSON syntax
  - ZERO floating-point literals (no '.', no 'e'/'E', no NaN/Infinity)
  - All integers fit within signed 64-bit range [-2^63, 2^63 - 1]
  - No duplicate keys within any object
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any, List, Tuple

INT64_MIN = -(1 << 63)
INT64_MAX = (1 << 63) - 1


class PureIntJsonError(ValueError):
    def __init__(self, msg: str, line: int, col: int) -> None:
        super().__init__(f"line {line}, col {col}: {msg}")
        self.line = line
        self.col = col


class PureIntJsonParser:
    def __init__(self, text: str, max_depth: int = 64) -> None:
        self.text = text
        self.n = len(text)
        self.pos = 0
        self.line = 1
        self.col = 1
        self.max_depth = max_depth

    def _peek(self) -> str:
        return self.text[self.pos] if self.pos < self.n else ""

    def _advance(self) -> str:
        ch = self.text[self.pos]
        self.pos += 1
        if ch == "\n":
            self.line += 1
            self.col = 1
        else:
            self.col += 1
        return ch

    def _skip_ws(self) -> None:
        while self.pos < self.n and self.text[self.pos] in (" ", "\t", "\r", "\n"):
            self._advance()

    def parse(self) -> Any:
        self._skip_ws()
        val = self._parse_value(0)
        self._skip_ws()
        if self.pos != self.n:
            raise PureIntJsonError(
                f"Unexpected trailing character {self._peek()!r}", self.line, self.col
            )
        return val

    def _parse_value(self, depth: int) -> Any:
        if depth > self.max_depth:
            raise PureIntJsonError("Maximum JSON nesting depth exceeded", self.line, self.col)
        self._skip_ws()
        ch = self._peek()
        if not ch:
            raise PureIntJsonError("Unexpected end of input", self.line, self.col)
        if ch == "{":
            return self._parse_object(depth + 1)
        if ch == "[":
            return self._parse_array(depth + 1)
        if ch == '"':
            return self._parse_string()
        if ch == "t":
            return self._parse_literal("true", True)
        if ch == "f":
            return self._parse_literal("false", False)
        if ch == "n":
            return self._parse_literal("null", None)
        if ch == "-" or ("0" <= ch <= "9"):
            return self._parse_int()
        raise PureIntJsonError(f"Unexpected token starting with {ch!r}", self.line, self.col)

    def _parse_literal(self, lit: str, value: Any) -> Any:
        start_line, start_col = self.line, self.col
        if self.text.startswith(lit, self.pos):
            for _ in lit:
                self._advance()
            return value
        raise PureIntJsonError(f"Invalid literal (expected {lit!r})", start_line, start_col)

    def _parse_string(self) -> str:
        start_line, start_col = self.line, self.col
        assert self._advance() == '"'
        chars: List[str] = []
        while self.pos < self.n:
            ch = self._advance()
            if ch == '"':
                return "".join(chars)
            if ord(ch) < 0x20:
                raise PureIntJsonError("Unescaped control character in string", self.line, self.col)
            if ch == "\\":
                if self.pos >= self.n:
                    raise PureIntJsonError("Unterminated escape sequence", self.line, self.col)
                esc = self._advance()
                if esc in ('"', "\\", "/"):
                    chars.append(esc)
                elif esc == "b":
                    chars.append("\b")
                elif esc == "f":
                    chars.append("\f")
                elif esc == "n":
                    chars.append("\n")
                elif esc == "r":
                    chars.append("\r")
                elif esc == "t":
                    chars.append("\t")
                elif esc == "u":
                    hex_digits = self.text[self.pos : self.pos + 4]
                    if len(hex_digits) < 4 or any(c not in "0123456789abcdefABCDEF" for c in hex_digits):
                        raise PureIntJsonError("Invalid \\uXXXX escape", self.line, self.col)
                    for _ in range(4):
                        self._advance()
                    code = int(hex_digits, 16)
                    if 0xD800 <= code <= 0xDBFF:
                        if not self.text.startswith("\\u", self.pos):
                            raise PureIntJsonError("Unpaired high surrogate", self.line, self.col)
                        self._advance()
                        self._advance()
                        low_hex = self.text[self.pos : self.pos + 4]
                        if len(low_hex) < 4 or any(c not in "0123456789abcdefABCDEF" for c in low_hex):
                            raise PureIntJsonError("Invalid low surrogate escape", self.line, self.col)
                        for _ in range(4):
                            self._advance()
                        low = int(low_hex, 16)
                        if not (0xDC00 <= low <= 0xDFFF):
                            raise PureIntJsonError("Invalid surrogate pair", self.line, self.col)
                        code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00)
                    elif 0xDC00 <= code <= 0xDFFF:
                        raise PureIntJsonError("Unpaired low surrogate", self.line, self.col)
                    chars.append(chr(code))
                else:
                    raise PureIntJsonError(f"Invalid escape \\{esc}", self.line, self.col)
            else:
                chars.append(ch)
        raise PureIntJsonError("Unterminated string", start_line, start_col)

    def _parse_int(self) -> int:
        start_pos = self.pos
        start_line, start_col = self.line, self.col
        if self._peek() == "-":
            self._advance()
        if self.pos >= self.n or not ("0" <= self._peek() <= "9"):
            raise PureIntJsonError("Expected digit in integer", start_line, start_col)
        if self._peek() == "0":
            self._advance()
            if self.pos < self.n and ("0" <= self._peek() <= "9"):
                raise PureIntJsonError("Leading zeros not permitted in JSON", start_line, start_col)
        else:
            while self.pos < self.n and ("0" <= self._peek() <= "9"):
                self._advance()
        # Strictly reject floating-point or scientific notation
        nxt = self._peek()
        if nxt in (".", "e", "E"):
            raise PureIntJsonError(
                f"Floating-point or scientific notation token forbidden (saw {nxt!r})",
                self.line,
                self.col,
            )
        raw = self.text[start_pos : self.pos]
        if raw == "-0":
            raise PureIntJsonError("Negative zero '-0' forbidden in pure-int JSON", start_line, start_col)
        val = int(raw)
        if val < INT64_MIN or val > INT64_MAX:
            raise PureIntJsonError(f"Integer {raw} out of int64 range", start_line, start_col)
        return val

    def _parse_array(self, depth: int) -> List[Any]:
        assert self._advance() == "["
        items: List[Any] = []
        self._skip_ws()
        if self._peek() == "]":
            self._advance()
            return items
        while True:
            items.append(self._parse_value(depth))
            self._skip_ws()
            ch = self._peek()
            if ch == ",":
                self._advance()
                continue
            if ch == "]":
                self._advance()
                return items
            raise PureIntJsonError(f"Expected ',' or ']' in array, saw {ch!r}", self.line, self.col)

    def _parse_object(self, depth: int) -> dict[str, Any]:
        assert self._advance() == "{"
        obj: dict[str, Any] = {}
        self._skip_ws()
        if self._peek() == "}":
            self._advance()
            return obj
        while True:
            self._skip_ws()
            if self._peek() != '"':
                raise PureIntJsonError("Expected string key in object", self.line, self.col)
            key_line, key_col = self.line, self.col
            key = self._parse_string()
            if key in obj:
                raise PureIntJsonError(f"Duplicate object key {key!r}", key_line, key_col)
            self._skip_ws()
            if self._peek() != ":":
                raise PureIntJsonError("Expected ':' after object key", self.line, self.col)
            self._advance()
            obj[key] = self._parse_value(depth)
            self._skip_ws()
            ch = self._peek()
            if ch == ",":
                self._advance()
                continue
            if ch == "}":
                self._advance()
                return obj
            raise PureIntJsonError(f"Expected ',' or '}}' in object, saw {ch!r}", self.line, self.col)


def parse_pure_int_json(text: str) -> Any:
    return PureIntJsonParser(text).parse()


def run_self_test() -> int:
    bad_inputs: List[Tuple[str, str]] = [
        ("decimal_float", '{"speed": 1.5}'),
        ("zero_float", '{"speed": 0.0}'),
        ("neg_zero", '{"speed": -0}'),
        ("sci_lower", '{"range": 1e3}'),
        ("sci_upper", '{"range": 2E-1}'),
        ("leading_zero", '{"id": 01}'),
        ("overflow_pos", '{"big": 9223372036854775808}'),
        ("overflow_neg", '{"big": -9223372036854775809}'),
        ("duplicate_key", '{"a": 1, "a": 2}'),
        ("nan", '{"x": NaN}'),
    ]
    for name, payload in bad_inputs:
        try:
            parse_pure_int_json(payload)
            print(f"[SELF-TEST FAIL] Bad JSON '{name}' was accepted!", file=sys.stderr)
            return 1
        except PureIntJsonError:
            pass

    good_payload = """
    {
      "schema_version": 4,
      "tile_size_cm": 300,
      "global_multiplier_clamp_bps": [2500, 22500],
      "limits": {
        "min_i64": -9223372036854775808,
        "max_i64": 9223372036854775807,
        "zero": 0,
        "enabled": true,
        "disabled": false,
        "optional": null,
        "note": "1.5 inside string is fine"
      }
    }
    """
    parsed = parse_pure_int_json(good_payload)
    assert parsed["schema_version"] == 4
    assert parsed["limits"]["min_i64"] == INT64_MIN
    assert parsed["limits"]["max_i64"] == INT64_MAX
    print(f"[OK] validate_ruleset.py self-test passed ({len(bad_inputs)} negative + 1 nested positive case).")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="IRON HORIZON v4.1 Pure-Integer JSON Ruleset Validator")
    parser.add_argument("paths", nargs="*", help="JSON files or directories to validate (e.g. data/)")
    parser.add_argument("--self-test", action="store_true", help="Run built-in validation self-tests")
    args = parser.parse_args()

    if args.self_test:
        rc = run_self_test()
        if rc != 0:
            return rc

    json_files: List[Path] = []
    for raw in args.paths:
        p = Path(raw)
        if not p.exists():
            print(f"[FAIL] Path not found: {p}", file=sys.stderr)
            return 1
        if p.is_file():
            json_files.append(p)
        else:
            json_files.extend(sorted(p.rglob("*.json")))

    if not json_files:
        if args.self_test:
            return 0
        print("[OK] No JSON ruleset files present to validate yet.")
        return 0

    errors = 0
    for jf in json_files:
        try:
            parse_pure_int_json(jf.read_text(encoding="utf-8"))
        except PureIntJsonError as exc:
            print(f"[FAIL] {jf}: {exc}", file=sys.stderr)
            errors += 1

    if errors:
        return 1

    print(f"[OK] validate_ruleset.py passed: {len(json_files)} JSON file(s) validated as pure-integer.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
