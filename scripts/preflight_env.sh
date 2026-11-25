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
        ver="$("$cmd" --version 2>&1 | grep -v '^[[:space:]]*$' | grep -v '^---' | head -n 1 || true)"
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
check_optional "java" "java" "required in M04+ for Android Kotlin plugin & Gradle (JDK 17+)"
check_optional "gradle" "gradle" "required in M04+ for Android Kotlin plugin & PAD"

# Android SDK / build-tools / aapt2 / apkanalyzer detection
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -n "$SDK_ROOT" && -d "$SDK_ROOT" ]]; then
    printf "[OPT]  %-14s : %s\n" "ANDROID_SDK" "$SDK_ROOT"
    AAPT2_BIN="$(find "$SDK_ROOT/build-tools" -maxdepth 2 -name aapt2 -type f 2>/dev/null | sort -V | tail -n 1 || true)"
    if [[ -n "$AAPT2_BIN" ]]; then
        printf "[OPT]  %-14s : %s\n" "aapt2" "$AAPT2_BIN"
    else
        printf "[INFO] %-14s : not installed (required in M04+ for manifest/APK checks)\n" "aapt2"
    fi
    APKANALYZER_BIN="$(find "$SDK_ROOT/cmdline-tools" -maxdepth 3 -name apkanalyzer -type f 2>/dev/null | sort -V | tail -n 1 || true)"
    if [[ -n "$APKANALYZER_BIN" ]]; then
        printf "[OPT]  %-14s : %s\n" "apkanalyzer" "$APKANALYZER_BIN"
    else
        printf "[INFO] %-14s : not installed (optional in M04+ alongside aapt2)\n" "apkanalyzer"
    fi
else
    printf "[INFO] %-14s : ANDROID_SDK_ROOT not set (required in M04+ for Android builds)\n" "ANDROID_SDK"
fi

# Android NDK r28b+ & llvm-readelf detection
NDK_DIR="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK_DIR" && -n "$SDK_ROOT" && -d "$SDK_ROOT/ndk" ]]; then
    NDK_DIR="$(find "$SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | sort -V | tail -n 1 || true)"
fi
if [[ -n "$NDK_DIR" && -d "$NDK_DIR" ]]; then
    NDK_REV="unknown"
    if [[ -f "$NDK_DIR/source.properties" ]]; then
        NDK_REV="$(grep -E '^Pkg\.Revision' "$NDK_DIR/source.properties" | cut -d'=' -f2 | xargs || echo unknown)"
    fi
    printf "[OPT]  %-14s : %s (rev %s)\n" "ANDROID_NDK" "$NDK_DIR" "$NDK_REV"
    LLVM_READELF_BIN="$(find "$NDK_DIR/toolchains/llvm/prebuilt" -name llvm-readelf -type f 2>/dev/null | head -n 1 || true)"
    if [[ -n "$LLVM_READELF_BIN" ]]; then
        printf "[OPT]  %-14s : %s\n" "llvm-readelf" "$LLVM_READELF_BIN"
    fi
else
    printf "[INFO] %-14s : ANDROID_NDK_HOME not set (required in M04+ for arm64 16KB ELF)\n" "ANDROID_NDK"
    check_optional "llvm-readelf" "llvm-readelf" "ships with NDK r28b+ for 16KB ELF PT_LOAD check"
fi

check_optional "bundletool" "bundletool" "required in M04/M10 for PAD .aab size budget gate"
check_optional "go" "go" "required in M05+ for relay_server_go"
check_optional "docker" "docker" "optional in M05/M10 for local postgres + relay stack"

if [[ "$REQUIRED_FAIL" -ne 0 ]]; then
    echo "Preflight FAILED: one or more required M01 tools are missing." >&2
    exit 1
fi

echo "Preflight PASSED: Desktop C++20 deterministic build toolchain is ready."
exit 0
