#!/usr/bin/env bash
set -euo pipefail

# IRON HORIZON: TACTICAL COMMAND — Android NDK r28b+ (16KB ELF) + Kotlin Plugin + PAD Build Script (M04)
# Gracefully reports missing local Android SDK/NDK tools via preflight_env.sh unless --strict is passed.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

MODE="all"
STRICT=0
BUILD_DIR="build-android-arm64"

for arg in "$@"; do
    case "$arg" in
        --plugin-only) MODE="plugin" ;;
        --native-only) MODE="native" ;;
        --all)         MODE="all" ;;
        --strict)      STRICT=1 ;;
        -h|--help)
            echo "Usage: $0 [--all|--plugin-only|--native-only] [--strict]"
            exit 0
            ;;
        *)
            echo "[ERROR] Unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

echo "=== IRON HORIZON M04: Android arm64 (16KB ELF), Kotlin Plugin & PAD Build ==="
bash "$ROOT_DIR/scripts/preflight_env.sh"

SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
NDK_DIR="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK_DIR" && -n "$SDK_ROOT" && -d "$SDK_ROOT/ndk" ]]; then
    NDK_DIR="$(find "$SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | sort -V | tail -n 1 || true)"
fi

BUILT_AAR=""
BUILT_SO=""
SKIPPED_REASONS=()

# 1. Build Godot v2 Kotlin Android Plugin (.aar)
if [[ "$MODE" == "all" || "$MODE" == "plugin" ]]; then
    if command -v gradle >/dev/null 2>&1 && command -v java >/dev/null 2>&1 && [[ -n "$SDK_ROOT" && -d "$SDK_ROOT/platforms/android-36" ]]; then
        echo "--- [M04 1/3] Building android_plugin_kotlin Release .aar (compileSdk 36, minSdk 26) ---"
        ANDROID_SDK_ROOT="$SDK_ROOT" gradle -p "$ROOT_DIR/android_plugin_kotlin" copyReleasePluginToGodot --no-daemon
        BUILT_AAR="$ROOT_DIR/godot_client/android/plugins/IronHorizonAndroidPlugin-release.aar"
        if [[ ! -f "$BUILT_AAR" ]]; then
            echo "[FAIL] Expected .aar not found at $BUILT_AAR" >&2
            exit 1
        fi
        echo "[OK] Built Kotlin plugin AAR: $BUILT_AAR ($(du -h "$BUILT_AAR" | cut -f1))"
    else
        MSG="Kotlin .aar build skipped locally (requires gradle + JDK 17+ + ANDROID_SDK_ROOT with platforms/android-36)"
        echo "[INFO] $MSG"
        SKIPPED_REASONS+=("$MSG")
        if [[ "$STRICT" -eq 1 ]]; then
            echo "[FAIL] --strict mode enabled: $MSG" >&2
            exit 1
        fi
    fi
fi

# 2. Cross-compile sim_bridge_gdext for Android arm64-v8a with 16KB ELF alignment (NDK r28b+)
if [[ "$MODE" == "all" || "$MODE" == "native" ]]; then
    if [[ -n "$NDK_DIR" && -d "$NDK_DIR" ]]; then
        echo "--- [M04 2/3] Cross-compiling sim_bridge_gdext (arm64-v8a, 16KB ELF, NDK r28b+) ---"
        export ANDROID_NDK_HOME="$NDK_DIR"
        cmake -B "$BUILD_DIR" -G Ninja \
            -DCMAKE_BUILD_TYPE=Release \
            -DCMAKE_TOOLCHAIN_FILE="$ROOT_DIR/cmake/toolchains/android_arm64_16kb.cmake" \
            -DIRON_HORIZON_BUILD_TESTS=OFF \
            -DIRON_HORIZON_BUILD_GDEXT=ON
        cmake --build "$BUILD_DIR" --target sim_bridge_gdext -j"$(nproc)"
        BUILT_SO="$ROOT_DIR/godot_client/bin/libiron_horizon_gdext.android.template_release.arm64.so"
        if [[ ! -f "$BUILT_SO" ]]; then
            echo "[FAIL] Expected arm64 GDExtension .so not found at $BUILT_SO" >&2
            exit 1
        fi
        echo "[OK] Built Android arm64 16KB .so: $BUILT_SO ($(du -h "$BUILT_SO" | cut -f1))"
    else
        MSG="Android arm64-v8a NDK cross-compile skipped locally (ANDROID_NDK_HOME r28b+ not installed; CI-gated in .github/workflows/ci.yml)"
        echo "[INFO] $MSG"
        SKIPPED_REASONS+=("$MSG")
        if [[ "$STRICT" -eq 1 ]]; then
            echo "[FAIL] --strict mode enabled: $MSG" >&2
            exit 1
        fi
    fi
fi

# 3. Run automated artifact verification on everything produced + manifest/PAD configs
echo "--- [M04 3/3] Verifying Android Manifest, PAD Config, and Built Artifacts ---"
VERIFY_ARGS=(--manifest "$ROOT_DIR/godot_client/android/build/AndroidManifest.xml" --pad-root "$ROOT_DIR/godot_client/android/build")
if [[ -n "$BUILT_AAR" ]]; then
    VERIFY_ARGS+=(--aar "$BUILT_AAR")
fi
if [[ -n "$BUILT_SO" ]]; then
    VERIFY_ARGS+=(--so "$BUILT_SO")
fi
if [[ "$STRICT" -eq 1 ]]; then
    VERIFY_ARGS+=(--strict)
fi

bash "$ROOT_DIR/scripts/verify_android_artifacts.sh" "${VERIFY_ARGS[@]}"

if [[ "${#SKIPPED_REASONS[@]}" -gt 0 ]]; then
    echo "=== M04 Build Summary: Local available checks PASSED; CI-Gated items: ==="
    for reason in "${SKIPPED_REASONS[@]}"; do
        echo "  - $reason"
    done
else
    echo "=== M04 Build Summary: ALL Android arm64, Kotlin Plugin, and PAD checks PASSED ==="
fi
