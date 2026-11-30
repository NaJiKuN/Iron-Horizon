#!/usr/bin/env bash
set -euo pipefail

# =============================================================================
# IRON HORIZON: TACTICAL COMMAND (v4.2) — Play Asset Delivery (PAD) AAB Builder (M04)
# =============================================================================
# Builds:
#   - arm64-v8a `sim_bridge_gdext` (`default = []`, 16KB ELF, 0 `libc++_shared.so`)
#   - `android_plugin_kotlin` release `.aar` (`compileOnly` Godot 4.4.1.stable)
#   - External `pixel_pack.pck` -> `pad_pixel_pack/src/main/assets/` (`<= 220 MB`)
#   - External `audio_pack.pck` -> `pad_audio_pack/src/main/assets/` (`<= 260 MB`)
#   - Native Godot Release `.aab` (`Android AAB (Play Store PAD)`, `Base <= 160 MB`, `Total <= 940 MB`)
#   - Runs `scripts/verify_android_artifacts.sh` (pass `--store-release` for strict 16KB `libgodot_android.so`).

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export PATH="$HOME/.cargo/bin:$PATH"

STORE_RELEASE=0
SKIP_GODOT_EXPORT=0

for arg in "$@"; do
    case "$arg" in
        --store-release) STORE_RELEASE=1 ;;
        --skip-godot-export) SKIP_GODOT_EXPORT=1 ;;
        *)
            echo "[build-pad] ERROR: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

export ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$ANDROID_SDK_ROOT" && -d "/opt/android/sdk" ]]; then
    export ANDROID_SDK_ROOT="/opt/android/sdk"
fi
export ANDROID_HOME="${ANDROID_HOME:-$ANDROID_SDK_ROOT}"

if [[ -z "${ANDROID_NDK_HOME:-}" && -n "$ANDROID_SDK_ROOT" && -d "$ANDROID_SDK_ROOT/ndk" ]]; then
    export ANDROID_NDK_HOME="$(find "$ANDROID_SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -n 1 || true)"
fi

if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "$ANDROID_NDK_HOME" ]]; then
    echo "[build-pad] DIAGNOSTIC: ANDROID_NDK_HOME (NDK r28b+) is not configured." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

if ! command -v cargo-ndk >/dev/null 2>&1; then
    echo "[build-pad] DIAGNOSTIC: cargo-ndk is not installed." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

# 1. Cross-compile arm64-v8a release bridge (`default = []`, 16KB ELF)
echo "=== [build-pad] Step 1: cargo-ndk arm64-v8a release (16KB ELF, default=[]) ==="
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

mkdir -p godot_client/bin/android target/android \
    godot_client/android/build/pad_pixel_pack/src/main/assets \
    godot_client/android/build/pad_audio_pack/src/main/assets \
    godot_client/android/build/pad_expansion_v11/src/main/assets

cargo ndk -t arm64-v8a --platform 26 build --release -p sim_bridge_gdext
ARM64_SO="target/aarch64-linux-android/release/libsim_bridge_gdext.so"
cp "$ARM64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_debug.arm64.so
cp "$ARM64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_release.arm64.so

# 2. Build Kotlin Plugin `.aar`
echo "=== [build-pad] Step 2: Building android_plugin_kotlin release .aar ==="
GRADLE_BIN=""
if [[ -x android_plugin_kotlin/gradlew ]]; then
    GRADLE_BIN="./gradlew"
elif command -v gradle >/dev/null 2>&1; then
    GRADLE_BIN="$(command -v gradle)"
fi
AAR_PATH="godot_client/android/plugins/IronHorizonAndroidPlugin.release.aar"
if [[ -n "$GRADLE_BIN" ]]; then
    (cd android_plugin_kotlin && "$GRADLE_BIN" assembleRelease copyReleaseAarToGodot --no-daemon)
    cp android_plugin_kotlin/IronHorizonAndroidPlugin.gdap godot_client/android/plugins/IronHorizonAndroidPlugin.gdap
else
    echo "[build-pad] DIAGNOSTIC: gradle not found; cannot build Kotlin .aar" >&2
    exit 1
fi

# 3. Stage external PAD `.pck` manifests (`pixel_pack.pck` & `audio_pack.pck`)
echo "=== [build-pad] Step 3: Staging external PAD resource packs ==="
PIXEL_PCK="godot_client/android/build/pad_pixel_pack/src/main/assets/pixel_pack.pck"
AUDIO_PCK="godot_client/android/build/pad_audio_pack/src/main/assets/audio_pack.pck"

# Generate valid Godot 4.4 GDPC v2 header packs when pre-baked M09b assets are not yet present
python3 - "$PIXEL_PCK" "$AUDIO_PCK" <<'PYEOF'
import os, struct, sys

def write_minimal_godot_pck(path: str):
    if os.path.exists(path) and os.path.getsize(path) >= 128:
        return
    # Godot 4.4 PCK format v2 header (magic 'GDPC', ver=2, godot=4.4.1, flags=0, file_base=96, reserved=16*u32, file_count=0)
    header = struct.pack("<4sIIIIIQ16II", b"GDPC", 2, 4, 4, 1, 0, 96, *([0] * 16), 0)
    with open(path, "wb") as f:
        f.write(header)

for p in sys.argv[1:]:
    write_minimal_godot_pck(p)
PYEOF

AAB_OUT="target/android/iron_horizon_pad.aab"
VERIFY_ARGS=(
    --so godot_client/bin/android/libsim_bridge_gdext.android.template_release.arm64.so
    --aar "$AAR_PATH"
)
if [[ "$STORE_RELEASE" -eq 1 ]]; then
    VERIFY_ARGS+=(--store-release)
fi

TEMPLATE_DIR="$HOME/.local/share/godot/export_templates/4.4.1.stable"
if [[ "$SKIP_GODOT_EXPORT" -eq 0 ]]; then
    if ! command -v godot >/dev/null 2>&1 || [[ ! -f "$TEMPLATE_DIR/android_release.apk" ]]; then
        echo "[build-pad] DIAGNOSTIC: Godot 4.4.1 or Android export templates missing; verifying .so & .aar only" >&2
        ./scripts/verify_android_artifacts.sh "${VERIFY_ARGS[@]}"
        exit 0
    fi

    echo "=== [build-pad] Step 4: Preparing Gradle 8.11.1 / AGP 8.9.1 PAD template & exporting native Godot AAB ==="
    ./scripts/prepare_godot_android_build.sh --pad
    godot --headless --path godot_client --import --quit >/dev/null 2>&1 || true
    if [[ "$STORE_RELEASE" -eq 1 ]]; then
        godot --headless --path godot_client --export-release "Android AAB (Play Store PAD)" "$ROOT_DIR/$AAB_OUT"
    else
        godot --headless --path godot_client --export-debug "Android AAB (Play Store PAD)" "$ROOT_DIR/$AAB_OUT"
    fi
    VERIFY_ARGS+=(--aab "$AAB_OUT")
fi

echo "=== [build-pad] Step 5: Verifying PAD AAB & ELF Artifacts ==="
./scripts/verify_android_artifacts.sh "${VERIFY_ARGS[@]}"
echo "[build-pad] DONE"
