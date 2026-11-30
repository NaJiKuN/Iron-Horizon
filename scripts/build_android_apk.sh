#!/usr/bin/env bash
set -euo pipefail

# =============================================================================
# IRON HORIZON: TACTICAL COMMAND (v4.2) — Direct Android APK Build Pipeline (M04)
# =============================================================================
# 1. Cross-compiles `crates/sim_bridge_gdext` (`default = []`, 0 `dev_inspector`,
#    16KB ELF page alignment, 0 `libc++_shared.so`) via `cargo-ndk` (NDK r28b+).
# 2. Builds `android_plugin_kotlin` `.aar` (`compileOnly` Godot 4.4.1.stable).
# 3. Exports native Godot `.apk` (`Android APK (Phone & Emulator)`).
# 4. Runs `scripts/verify_android_artifacts.sh`.
# 5. Optionally installs & launches via `adb` when `--install` is passed.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export PATH="$HOME/.cargo/bin:$PATH"

WITH_X86_64=0
INSTALL_ADB=0
SKIP_GODOT_EXPORT=0
STORE_RELEASE=0

for arg in "$@"; do
    case "$arg" in
        --with-x86_64) WITH_X86_64=1 ;;
        --install) INSTALL_ADB=1 ;;
        --skip-godot-export) SKIP_GODOT_EXPORT=1 ;;
        --store-release) STORE_RELEASE=1 ;;
        *)
            echo "[build-apk] ERROR: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

# Auto-detect Android SDK & NDK r28b+
export ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$ANDROID_SDK_ROOT" && -d "/opt/android/sdk" ]]; then
    export ANDROID_SDK_ROOT="/opt/android/sdk"
fi
export ANDROID_HOME="${ANDROID_HOME:-$ANDROID_SDK_ROOT}"

if [[ -z "${ANDROID_NDK_HOME:-}" && -n "$ANDROID_SDK_ROOT" && -d "$ANDROID_SDK_ROOT/ndk" ]]; then
    export ANDROID_NDK_HOME="$(find "$ANDROID_SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -n 1 || true)"
fi

if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "$ANDROID_NDK_HOME" ]]; then
    echo "[build-apk] DIAGNOSTIC: ANDROID_NDK_HOME (NDK r28b+) is not configured." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

if ! command -v cargo-ndk >/dev/null 2>&1; then
    echo "[build-apk] DIAGNOSTIC: cargo-ndk is not installed (run: cargo install cargo-ndk --locked)." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

# 1. Cross-compile Rust GDExtension (`default = []`, strictly excluding `dev_inspector`)
echo "=== [build-apk] Step 1: cargo-ndk arm64-v8a (16KB ELF, default=[]) ==="
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"
export CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

mkdir -p godot_client/bin/android target/android

cargo ndk -t arm64-v8a --platform 26 build --release -p sim_bridge_gdext
ARM64_SO="target/aarch64-linux-android/release/libsim_bridge_gdext.so"
cp "$ARM64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_debug.arm64.so
cp "$ARM64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_release.arm64.so

SO_VERIFY_ARGS=(
    --so godot_client/bin/android/libsim_bridge_gdext.android.template_release.arm64.so
)

if [[ "$WITH_X86_64" -eq 1 ]]; then
    echo "=== [build-apk] Step 1b: cargo-ndk x86_64 emulator ABI (16KB ELF) ==="
    cargo ndk -t x86_64 --platform 26 build --release -p sim_bridge_gdext
    X64_SO="target/x86_64-linux-android/release/libsim_bridge_gdext.so"
    cp "$X64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_debug.x86_64.so
    cp "$X64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_release.x86_64.so
    SO_VERIFY_ARGS+=(--so godot_client/bin/android/libsim_bridge_gdext.android.template_release.x86_64.so)
fi

# 2. Build Kotlin Godot v2 Plugin `.aar`
echo "=== [build-apk] Step 2: Building android_plugin_kotlin release .aar ==="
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
    echo "[build-apk] DIAGNOSTIC: gradle not found; cannot compile android_plugin_kotlin .aar" >&2
    exit 1
fi

# 3. Export Native Godot APK (`Android APK (Phone & Emulator)`)
APK_OUT="target/android/iron_horizon_dev.apk"
VERIFY_EXTRA=()
if [[ "$STORE_RELEASE" -eq 1 ]]; then
    VERIFY_EXTRA+=(--store-release)
fi

TEMPLATE_DIR="$HOME/.local/share/godot/export_templates/4.4.1.stable"
if [[ "$SKIP_GODOT_EXPORT" -eq 0 ]]; then
    if ! command -v godot >/dev/null 2>&1; then
        echo "[build-apk] DIAGNOSTIC: godot 4.4.1-stable not found in PATH; skipping APK export" >&2
        ./scripts/verify_android_artifacts.sh "${SO_VERIFY_ARGS[@]}" --aar "$AAR_PATH" "${VERIFY_EXTRA[@]}"
        exit 0
    fi
    if [[ ! -f "$TEMPLATE_DIR/android_debug.apk" ]]; then
        echo "[build-apk] DIAGNOSTIC: Godot 4.4.1 Android export templates missing at $TEMPLATE_DIR" >&2
        ./scripts/verify_android_artifacts.sh "${SO_VERIFY_ARGS[@]}" --aar "$AAR_PATH" "${VERIFY_EXTRA[@]}"
        exit 0
    fi

    echo "=== [build-apk] Step 3: Preparing Gradle 8.11.1 / AGP 8.9.1 template & exporting native Godot APK ==="
    ./scripts/prepare_godot_android_build.sh
    godot --headless --path godot_client --import --quit >/dev/null 2>&1 || true
    godot --headless --path godot_client --export-debug "Android APK (Phone & Emulator)" "$ROOT_DIR/$APK_OUT"
    VERIFY_EXTRA+=(--apk "$APK_OUT")
fi

# 4. Run Artifact Verifier
echo "=== [build-apk] Step 4: Verifying Android Artifacts ==="
./scripts/verify_android_artifacts.sh "${SO_VERIFY_ARGS[@]}" --aar "$AAR_PATH" "${VERIFY_EXTRA[@]}"

# 5. Optional ADB Install & 15s Crash-Free Boot Check
if [[ "$INSTALL_ADB" -eq 1 && -f "$APK_OUT" ]] && command -v adb >/dev/null 2>&1; then
    DEVICE_COUNT="$(adb devices | awk 'NR>1 && $2=="device" { count++ } END { print count+0 }')"
    if [[ "$DEVICE_COUNT" -gt 0 ]]; then
        echo "=== [build-apk] Step 5: Installing & launching on connected ADB device ==="
        adb logcat -c
        adb install -r "$APK_OUT"
        adb shell am start -n com.ironhorizon.tacticalcommand/com.godot.game.GodotApp
        sleep 15
        if adb logcat -d | grep -Eq 'FATAL EXCEPTION|Fatal signal'; then
            echo "[build-apk] FAIL: Native crash or FATAL EXCEPTION detected in 15s adb logcat!" >&2
            adb logcat -d | grep -E -A 20 'FATAL EXCEPTION|Fatal signal' >&2
            exit 1
        fi
        echo "[build-apk] PASS: 15s live ADB boot completed with 0 native crashes / FATAL EXCEPTIONs"
    else
        echo "[build-apk] INFO: --install requested, but no online ADB device/emulator detected"
    fi
fi

echo "[build-apk] DONE"
