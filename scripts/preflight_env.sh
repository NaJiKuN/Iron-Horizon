#!/usr/bin/env bash
set -euo pipefail

echo "=== IRON HORIZON: TACTICAL COMMAND — Preflight Environment Check ==="

REQUIRED_FAIL=0

check_required() {
    local name="$1"
    local cmd="$2"
    if command -v "$cmd" >/dev/null 2>&1; then
        local ver
        ver="$("$cmd" --version 2>&1 | head -n 1 || true)"
        printf "[OK]   %-14s : %s\n" "$name" "$ver"
    else
        printf "[FAIL] %-14s : not found in PATH\n" "$name"
        REQUIRED_FAIL=1
    fi
}

check_optional() {
    local name="$1"
    local cmd="$2"
    local note="$3"
    if command -v "$cmd" >/dev/null 2>&1; then
        local ver
        ver="$("$cmd" --version 2>&1 | head -n 1 || true)"
        printf "[OPT]  %-14s : %s\n" "$name" "$ver"
    else
        printf "[INFO] %-14s : not installed (%s)\n" "$name" "$note"
    fi
}

check_required "cmake" "cmake"

if command -v clang++ >/dev/null 2>&1; then
    printf "[OK]   %-14s : %s\n" "clang++" "$(clang++ --version | head -n 1)"
elif command -v g++ >/dev/null 2>&1; then
    printf "[OK]   %-14s : %s\n" "g++" "$(g++ --version | head -n 1)"
else
    printf "[FAIL] %-14s : neither clang++ nor g++ found\n" "C++20 compiler"
    REQUIRED_FAIL=1
fi

if command -v g++ >/dev/null 2>&1 && command -v clang++ >/dev/null 2>&1; then
    printf "[OK]   %-14s : %s\n" "g++" "$(g++ --version | head -n 1)"
fi

check_required "clang-tidy" "clang-tidy"
check_required "python3" "python3"
check_required "git" "git"

echo "--- Optional Milestone Tools (M03-M10) ---"
check_optional "godot" "godot" "required in M03+ for Godot 4.4.1 Vulkan Mobile client"
check_optional "gradle" "gradle" "required in M04+ for Android Kotlin plugin & PAD"
check_optional "go" "go" "required in M05+ for relay_server_go"
check_optional "docker" "docker" "optional in M05/M10 for local postgres + relay stack"

if [[ -n "${ANDROID_NDK_HOME:-}" && -d "${ANDROID_NDK_HOME}" ]]; then
    printf "[OPT]  %-14s : %s\n" "ANDROID_NDK" "${ANDROID_NDK_HOME}"
else
    printf "[INFO] %-14s : ANDROID_NDK_HOME not set (required in M04+ for arm64 16KB ELF)\n" "ANDROID_NDK"
fi

if [[ "$REQUIRED_FAIL" -ne 0 ]]; then
    echo "Preflight FAILED: one or more required M01 tools are missing." >&2
    exit 1
fi

echo "Preflight PASSED: Desktop C++20 deterministic build toolchain is ready."
exit 0
