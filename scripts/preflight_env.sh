#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

REQUIRE_GPU=0
for arg in "$@"; do
    case "$arg" in
        --require-gpu)
            REQUIRE_GPU=1
            ;;
        *)
            echo "[preflight] ERROR: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

echo "=== IRON HORIZON: TACTICAL COMMAND (v4.2) — Environment Preflight ==="

# 1. Mandatory Rust Toolchain & Cross-Compilation Gates
for required_cmd in rustc cargo rustfmt; do
    if ! command -v "$required_cmd" >/dev/null 2>&1; then
        echo "[preflight] FATAL: required tool '$required_cmd' not found in PATH ($PATH)" >&2
        exit 1
    fi
done

echo "[preflight] rustc:   $(rustc --version)"
echo "[preflight] cargo:   $(cargo --version)"
echo "[preflight] rustfmt: $(rustfmt --version)"

if ! cargo clippy --version >/dev/null 2>&1; then
    echo "[preflight] FATAL: 'cargo clippy' component is missing" >&2
    exit 1
fi
echo "[preflight] clippy:  $(cargo clippy --version)"

SYSROOT="$(rustc --print sysroot)"
HOST_TRIPLE="$(rustc -vV | awk '/^host:/ { print $2 }')"
if [[ ! -d "$SYSROOT/lib/rustlib/aarch64-linux-android" ]]; then
    echo "[preflight] FATAL: required Rust target 'aarch64-linux-android' is not installed under $SYSROOT" >&2
    exit 1
fi
echo "[preflight] target:  aarch64-linux-android (installed)"

SDK_DETECTED="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$SDK_DETECTED" || ! -d "$SDK_DETECTED" ]]; then
    for candidate in "/opt/android-sdk" "/opt/android/sdk" "$HOME/Android/Sdk"; do
        if [[ -d "$candidate" ]]; then
            SDK_DETECTED="$candidate"
            break
        fi
    done
fi
if [[ -n "$SDK_DETECTED" && -d "$SDK_DETECTED" ]]; then
    export ANDROID_SDK_ROOT="$SDK_DETECTED"
    export ANDROID_HOME="${ANDROID_HOME:-$SDK_DETECTED}"
fi

NDK_DETECTED="${ANDROID_NDK_HOME:-}"
if [[ ( -z "$NDK_DETECTED" || ! -d "$NDK_DETECTED" ) && -n "${ANDROID_SDK_ROOT:-}" && -d "${ANDROID_SDK_ROOT}/ndk" ]]; then
    NDK_DETECTED="$(find "${ANDROID_SDK_ROOT}/ndk" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -n 1 || true)"
fi
if [[ -n "$NDK_DETECTED" && -d "$NDK_DETECTED" ]]; then
    export ANDROID_NDK_HOME="$NDK_DETECTED"
fi

LLVM_OBJDUMP_BIN=""
if [[ -x "$SYSROOT/lib/rustlib/$HOST_TRIPLE/bin/llvm-objdump" ]]; then
    LLVM_OBJDUMP_BIN="$SYSROOT/lib/rustlib/$HOST_TRIPLE/bin/llvm-objdump"
elif [[ -n "${ANDROID_NDK_HOME:-}" ]]; then
    NDK_OBJDUMP="$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -maxdepth 3 -name llvm-objdump -type f 2>/dev/null | head -n 1 || true)"
    if [[ -n "$NDK_OBJDUMP" && -x "$NDK_OBJDUMP" ]]; then
        LLVM_OBJDUMP_BIN="$NDK_OBJDUMP"
    fi
elif command -v llvm-objdump >/dev/null 2>&1; then
    LLVM_OBJDUMP_BIN="$(command -v llvm-objdump)"
fi

if [[ -z "$LLVM_OBJDUMP_BIN" ]]; then
    echo "[preflight] FATAL: multi-target 'llvm-objdump' not found (install rustup component 'llvm-tools-preview' or set ANDROID_NDK_HOME)" >&2
    exit 1
fi
echo "[preflight] objdump: $LLVM_OBJDUMP_BIN"

# 2. GPU / Godot 4.4.1 / Xvfb / Mesa Software Rasterizer Probe
GODOT_BIN=""
if command -v godot >/dev/null 2>&1; then
    GODOT_BIN="$(command -v godot)"
elif command -v godot4 >/dev/null 2>&1; then
    GODOT_BIN="$(command -v godot4)"
fi

HAS_XVFB=0
if command -v xvfb-run >/dev/null 2>&1; then
    HAS_XVFB=1
fi

HAS_LAVAPIPE=0
if find /usr/share/vulkan/icd.d /etc/vulkan/icd.d -maxdepth 2 -name "*lvp*" 2>/dev/null | grep -q .; then
    HAS_LAVAPIPE=1
fi

HAS_LLVMPIPE=0
if find /usr/lib /lib -maxdepth 4 -name "swrast_dri.so" -o -name "libGLX_mesa.so*" 2>/dev/null | grep -q .; then
    HAS_LLVMPIPE=1
fi

if [[ -n "$GODOT_BIN" && "$HAS_XVFB" -eq 1 && "$HAS_LAVAPIPE" -eq 1 && "$HAS_LLVMPIPE" -eq 1 ]]; then
    echo "GPU_GATE_STATUS=READY (godot=$GODOT_BIN, xvfb-run=yes, lavapipe=yes, llvmpipe=yes)"
else
    echo "GPU_GATE_STATUS=BLOCKED (godot=${GODOT_BIN:-missing}, xvfb-run=$HAS_XVFB, lavapipe=$HAS_LAVAPIPE, llvmpipe=$HAS_LLVMPIPE)"
    if [[ "$REQUIRE_GPU" -eq 1 ]]; then
        echo "[preflight] FATAL: --require-gpu specified, but GPU visual verification dependencies are BLOCKED" >&2
        exit 1
    fi
fi

# 3. Optional Android / PAD / Backend Tooling Report (Non-Fatal on Pure-Rust / Desktop Runs)
if command -v cargo-ndk >/dev/null 2>&1; then
    echo "[preflight] optional cargo-ndk: $(cargo ndk --version)"
else
    echo "[preflight] optional cargo-ndk: not installed"
fi

if [[ -n "${ANDROID_SDK_ROOT:-}" && -d "${ANDROID_SDK_ROOT:-}" ]]; then
    echo "[preflight] optional ANDROID_SDK_ROOT: ${ANDROID_SDK_ROOT}"
else
    echo "[preflight] optional ANDROID_SDK_ROOT: not set"
fi

if [[ -n "${ANDROID_NDK_HOME:-}" && -d "${ANDROID_NDK_HOME:-}" ]]; then
    echo "[preflight] optional ANDROID_NDK_HOME: ${ANDROID_NDK_HOME}"
else
    echo "[preflight] optional ANDROID_NDK_HOME: not set"
fi

JAVA_HOME_DETECTED="${JAVA_HOME:-}"
if [[ -z "$JAVA_HOME_DETECTED" || ! -d "$JAVA_HOME_DETECTED" ]]; then
    for jdk_dir in "/usr/lib/jvm/java-17-openjdk-amd64" "/usr/lib/jvm/java-21-openjdk-amd64" "/usr/lib/jvm/temurin-21-jdk-amd64"; do
        if [[ -d "$jdk_dir" ]]; then
            JAVA_HOME_DETECTED="$jdk_dir"
            break
        fi
    done
fi
if [[ -n "$JAVA_HOME_DETECTED" && -d "$JAVA_HOME_DETECTED" ]]; then
    echo "[preflight] optional JAVA_HOME: $JAVA_HOME_DETECTED"
elif command -v java >/dev/null 2>&1; then
    echo "[preflight] optional java: $(java -version 2>&1 | head -n 1)"
else
    echo "[preflight] optional java: not installed"
fi

for opt_cmd in gradle docker; do
    if command -v "$opt_cmd" >/dev/null 2>&1; then
        echo "[preflight] optional $opt_cmd: $(command -v "$opt_cmd")"
    else
        echo "[preflight] optional $opt_cmd: not installed"
    fi
done

echo "[preflight] PASS"
