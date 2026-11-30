#!/usr/bin/env bash
set -euo pipefail

# =============================================================================
# IRON HORIZON: TACTICAL COMMAND (v4.2) — Direct Android APK Build Pipeline (M04)
# =============================================================================
# 1. Cross-compiles `crates/sim_bridge_gdext` (`default = []`, 0 `dev_inspector`,
#    16KB ELF page alignment, 0 `libc++_shared.so`) via `cargo-ndk` (NDK r28b+)
#    or direct NDK clang fallback when `cargo-ndk` is absent.
# 2. Builds `android_plugin_kotlin` `.aar` (`compileOnly` Godot 4.4.1.stable).
# 3. Ensures host Linux `libsim_bridge_gdext.so` exists for headless Godot export.
# 4. Exports native Godot `.apk` (`Android APK (Phone & Emulator)`).
# 5. Runs `scripts/verify_android_artifacts.sh`.
# 6. Optionally installs & launches via `adb` when `--install` is passed.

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
    echo "[build-apk] DIAGNOSTIC: ANDROID_NDK_HOME (NDK r28b+) is not configured." >&2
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
    echo "[build-apk] DIAGNOSTIC: neither cargo-ndk nor NDK clang ($NDK_LLVM_BIN/aarch64-linux-android26-clang) found." >&2
    ./scripts/preflight_env.sh || true
    exit 1
fi

# 1. Cross-compile Rust GDExtension (`default = []`, strictly excluding `dev_inspector`)
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"
export CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

mkdir -p godot_client/bin/android target/android

if [[ "$USE_CARGO_NDK" -eq 1 ]]; then
    echo "=== [build-apk] Step 1: cargo-ndk arm64-v8a (16KB ELF, default=[]) ==="
    cargo ndk -t arm64-v8a --platform 26 build --release -p sim_bridge_gdext
else
    echo "=== [build-apk] Step 1: direct NDK clang arm64-v8a (16KB ELF, default=[]) ==="
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_LLVM_BIN/aarch64-linux-android26-clang" \
    CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$NDK_LLVM_BIN/llvm-ar" \
    CC_aarch64_linux_android="$NDK_LLVM_BIN/aarch64-linux-android26-clang" \
    AR_aarch64_linux_android="$NDK_LLVM_BIN/llvm-ar" \
        cargo build --release -p sim_bridge_gdext --target aarch64-linux-android
fi

ARM64_SO="target/aarch64-linux-android/release/libsim_bridge_gdext.so"
cp "$ARM64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_debug.arm64.so
cp "$ARM64_SO" godot_client/bin/android/libsim_bridge_gdext.android.template_release.arm64.so

SO_VERIFY_ARGS=(
    --so godot_client/bin/android/libsim_bridge_gdext.android.template_release.arm64.so
)

if [[ "$WITH_X86_64" -eq 1 ]]; then
    if [[ "$USE_CARGO_NDK" -eq 1 ]]; then
        echo "=== [build-apk] Step 1b: cargo-ndk x86_64 emulator ABI (16KB ELF) ==="
        cargo ndk -t x86_64 --platform 26 build --release -p sim_bridge_gdext
    else
        echo "=== [build-apk] Step 1b: direct NDK clang x86_64 emulator ABI (16KB ELF) ==="
        if [[ ! -x "$NDK_LLVM_BIN/x86_64-linux-android26-clang" ]]; then
            echo "[build-apk] DIAGNOSTIC: $NDK_LLVM_BIN/x86_64-linux-android26-clang not found." >&2
            exit 1
        fi
        CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$NDK_LLVM_BIN/x86_64-linux-android26-clang" \
        CARGO_TARGET_X86_64_LINUX_ANDROID_AR="$NDK_LLVM_BIN/llvm-ar" \
        CC_x86_64_linux_android="$NDK_LLVM_BIN/x86_64-linux-android26-clang" \
        AR_x86_64_linux_android="$NDK_LLVM_BIN/llvm-ar" \
            cargo build --release -p sim_bridge_gdext --target x86_64-linux-android
    fi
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

EXPORT_PRESETS_BACKUP=""
restore_export_presets() {
    if [[ -n "$EXPORT_PRESETS_BACKUP" && -f "$EXPORT_PRESETS_BACKUP" ]]; then
        cp "$EXPORT_PRESETS_BACKUP" godot_client/export_presets.cfg
        rm -f "$EXPORT_PRESETS_BACKUP"
        EXPORT_PRESETS_BACKUP=""
    fi
}
trap restore_export_presets EXIT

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

    if [[ ! -f godot_client/bin/libsim_bridge_gdext.so ]]; then
        echo "=== [build-apk] Building host Linux libsim_bridge_gdext.so for headless Godot import/export ==="
        cargo build --release -p sim_bridge_gdext
        cp target/release/libsim_bridge_gdext.so godot_client/bin/libsim_bridge_gdext.so
    fi

    if [[ "$WITH_X86_64" -eq 1 ]]; then
        EXPORT_PRESETS_BACKUP="$(mktemp)"
        cp godot_client/export_presets.cfg "$EXPORT_PRESETS_BACKUP"
        python3 - godot_client/export_presets.cfg <<'PYEOF'
import sys

path = sys.argv[1]
with open(path, "r", encoding="utf-8") as f:
    lines = f.read().splitlines(keepends=True)

in_preset0 = False
out = []
for line in lines:
    stripped = line.strip()
    if stripped == "[preset.0.options]":
        in_preset0 = True
    elif stripped.startswith("[preset.") and stripped != "[preset.0.options]":
        in_preset0 = False
    if in_preset0 and stripped == "architectures/x86_64=false":
        line = line.replace("architectures/x86_64=false", "architectures/x86_64=true", 1)
    out.append(line)

with open(path, "w", encoding="utf-8") as f:
    f.writelines(out)
PYEOF
    fi

    echo "=== [build-apk] Step 3: Preparing Gradle 8.11.1 / AGP 8.9.1 template & exporting native Godot APK ==="
    ./scripts/prepare_godot_android_build.sh
    godot --headless --path godot_client --import --quit >/dev/null 2>&1 || true
    godot --headless --path godot_client --export-debug "Android APK (Phone & Emulator)" "$ROOT_DIR/$APK_OUT"
    restore_export_presets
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
        LOGCAT_ERR_RE='FATAL EXCEPTION|Fatal signal|Program linking failed|GL_MAX_FRAGMENT_UNIFORM_VECTORS|GDExtension dynamic library not found'
        if adb logcat -d | grep -Eq "$LOGCAT_ERR_RE"; then
            echo "[build-apk] FAIL: Fatal crash, shader link failure, or missing GDExtension detected in 15s adb logcat!" >&2
            adb logcat -d | grep -E -A 20 "$LOGCAT_ERR_RE" >&2
            exit 1
        fi
        echo "[build-apk] PASS: 15s live ADB boot completed with 0 fatal crashes, shader link errors, or GDExtension load errors"
    else
        echo "[build-apk] INFO: --install requested, but no online ADB device/emulator detected"
    fi
fi

echo "[build-apk] DONE"
