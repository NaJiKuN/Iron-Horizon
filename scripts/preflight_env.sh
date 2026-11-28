#!/usr/bin/env bash
set -euo pipefail

# IRON HORIZON: TACTICAL COMMAND (v4.1) — Environment Preflight Check
# Checks required Desktop C++20 core_sim toolchain and reports optional M03+/M04+/M05+ tools.

REQUIRE_GODOT=0
for arg in "$@"; do
    case "$arg" in
        --require-godot) REQUIRE_GODOT=1 ;;
        *)
            echo "[ERROR] Unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

MISSING_REQUIRED=0

check_req_cmd() {
    local name="$1"
    local cmd="$2"
    if command -v "$cmd" >/dev/null 2>&1; then
        local ver
        ver="$("$cmd" --version 2>&1 | head -n 1 || true)"
        printf "[OK]   %-16s : %s (%s)\n" "$name" "$(command -v "$cmd")" "$ver"
    else
        printf "[FAIL] %-16s : not found in PATH\n" "$name" >&2
        MISSING_REQUIRED=1
    fi
}

check_any_req_cmd() {
    local name="$1"
    shift
    for cmd in "$@"; do
        if command -v "$cmd" >/dev/null 2>&1; then
            local ver
            ver="$("$cmd" --version 2>&1 | head -n 1 || true)"
            printf "[OK]   %-16s : %s (%s)\n" "$name" "$(command -v "$cmd")" "$ver"
            return 0
        fi
    done
    printf "[FAIL] %-16s : none of [%s] found in PATH\n" "$name" "$*" >&2
    MISSING_REQUIRED=1
}

check_opt_cmd() {
    local name="$1"
    local note="$2"
    shift 2
    for cmd in "$@"; do
        if command -v "$cmd" >/dev/null 2>&1; then
            local ver
            ver="$("$cmd" --version 2>&1 | head -n 1 || true)"
            printf "[OK]   %-16s : %s (%s)\n" "$name" "$(command -v "$cmd")" "$ver"
            return 0
        fi
    done
    printf "[OPT]  %-16s : not installed (%s)\n" "$name" "$note"
    return 1
}

echo "=== IRON HORIZON v4.1 Preflight Environment Check ==="
echo "Host Architecture : $(uname -m)"
echo "OS                : $(uname -s) $(uname -r)"
echo ""
echo "--- Required Core C++20 Toolchain (M01+) ---"
check_req_cmd "cmake" "cmake"
check_any_req_cmd "C++20 compiler" "clang++" "g++"
check_any_req_cmd "objdump" "llvm-objdump" "objdump"
check_req_cmd "clang-tidy" "clang-tidy"
check_req_cmd "python3" "python3"

echo ""
echo "--- Optional / Later-Milestone Toolchains ---"
if ! check_opt_cmd "godot" "required for M03+ 2.5D slice" "godot4" "godot"; then
    if [[ "$REQUIRE_GODOT" -eq 1 ]]; then
        echo "[FAIL] --require-godot specified and Godot was not found." >&2
        MISSING_REQUIRED=1
    fi
fi

if [[ -n "${ANDROID_NDK_HOME:-}" && -d "${ANDROID_NDK_HOME}" ]]; then
    printf "[OK]   %-16s : %s\n" "ANDROID_NDK_HOME" "${ANDROID_NDK_HOME}"
else
    printf "[OPT]  %-16s : not set (required for M04+ NDK r28b+ builds)\n" "ANDROID_NDK_HOME"
fi

check_opt_cmd "gradle" "required for M04+ Kotlin Android Plugin" "gradle" || true
check_opt_cmd "go" "required for M05+ Lockstep Relay Server" "go" || true
check_opt_cmd "docker" "required for M05+/M10 local Postgres/Relay stack" "docker" || true
check_opt_cmd "npx" "optional for pixelforge-mcp sprite generation (Node.js >= 20)" "npx" || true

echo ""
if [[ "$MISSING_REQUIRED" -ne 0 ]]; then
    echo "=== PREFLIGHT FAILED: Install missing required tools above ===" >&2
    exit 1
fi

echo "=== PREFLIGHT PASSED (Desktop C++20 Toolchain Ready) ==="
exit 0
