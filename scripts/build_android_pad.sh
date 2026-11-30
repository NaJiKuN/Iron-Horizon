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
#   - Host Linux `libsim_bridge_gdext.so` (if missing) before headless export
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

# Auto-detect Android SDK (/opt/android-sdk first, then /opt/android/sdk, $HOME/Android/Sdk) & NDK r28b+
SDK_DETECTED="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$SDK_DETECTED" || ! -d "$SDK_DETECTED" ]]; then
    for candidate in "/opt/android-sdk" "/opt/android/sdk" "$HOME/Android/Sdk"; do
        if [[ -d "$candidate" ]]; then
            SDK_DETECTED="$candidate"
            break
        fi
    done
fi
export ANDROID_SDK_ROOT="$SDK_DETECTED"
export ANDROID_HOME="${ANDROID_HOME:-$SDK_DETECTED}"

if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "${ANDROID_NDK_HOME:-}" ]]; then
    if [[ -n "$ANDROID_SDK_ROOT" && -d "$ANDROID_SDK_ROOT/ndk" ]]; then
        export ANDROID_NDK_HOME="$(find "$ANDROID_SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -n 1 || true)"
    fi
fi

if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "$ANDROID_NDK_HOME" ]]; then
    echo "[build-pad] DIAGNOSTIC: ANDROID_NDK_HOME (NDK r28b+) is not configured." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

# Unify JAVA_HOME across gradlew & Godot editor_settings
if [[ -z "${JAVA_HOME:-}" || ! -d "${JAVA_HOME:-}" ]]; then
    for jdk_dir in "/usr/lib/jvm/java-17-openjdk-amd64" "/usr/lib/jvm/java-21-openjdk-amd64" "/usr/lib/jvm/temurin-21-jdk-amd64"; do
        if [[ -d "$jdk_dir" ]]; then
            export JAVA_HOME="$jdk_dir"
            break
        fi
    done
fi
if [[ -z "${JAVA_HOME:-}" || ! -d "${JAVA_HOME:-}" ]] && command -v java >/dev/null 2>&1; then
    export JAVA_HOME="$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")"
fi

NDK_LLVM_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
USE_CARGO_NDK=0
if command -v cargo-ndk >/dev/null 2>&1; then
    USE_CARGO_NDK=1
elif [[ ! -x "$NDK_LLVM_BIN/aarch64-linux-android26-clang" || ! -x "$NDK_LLVM_BIN/llvm-ar" ]]; then
    echo "[build-pad] DIAGNOSTIC: neither cargo-ndk nor NDK clang ($NDK_LLVM_BIN/aarch64-linux-android26-clang) found." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

# 1. Cross-compile arm64-v8a release bridge (`default = []`, 16KB ELF)
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

mkdir -p godot_client/bin/android target/android \
    godot_client/android/build/pad_pixel_pack/src/main/assets \
    godot_client/android/build/pad_audio_pack/src/main/assets \
    godot_client/android/build/pad_expansion_v11/src/main/assets

if [[ "$USE_CARGO_NDK" -eq 1 ]]; then
    echo "=== [build-pad] Step 1: cargo-ndk arm64-v8a release (16KB ELF, default=[]) ==="
    cargo ndk -t arm64-v8a --platform 26 build --release -p sim_bridge_gdext
else
    echo "=== [build-pad] Step 1: direct NDK clang arm64-v8a release (16KB ELF, default=[]) ==="
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_LLVM_BIN/aarch64-linux-android26-clang" \
    CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$NDK_LLVM_BIN/llvm-ar" \
    CC_aarch64_linux_android="$NDK_LLVM_BIN/aarch64-linux-android26-clang" \
    AR_aarch64_linux_android="$NDK_LLVM_BIN/llvm-ar" \
        cargo build --release -p sim_bridge_gdext --target aarch64-linux-android
fi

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

    if [[ ! -f godot_client/bin/libsim_bridge_gdext.so ]]; then
        echo "=== [build-pad] Building host Linux libsim_bridge_gdext.so for headless Godot import/export ==="
        cargo build --release -p sim_bridge_gdext
        cp target/release/libsim_bridge_gdext.so godot_client/bin/libsim_bridge_gdext.so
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
