#!/usr/bin/env bash
set -euo pipefail

# =============================================================================
# IRON HORIZON: TACTICAL COMMAND (v4.2) — Android Artifact & PAD Verifier (M04)
# =============================================================================
# Enforces:
#   1. project.godot `window/handheld/orientation=4` & export_presets.cfg `screen/immersive_mode=true`
#   2. `android_plugin_kotlin` strict `compileOnly` Godot dependency (0 Godot classes in .aar)
#   3. `llvm-readelf -l` PT_LOAD Align >= 0x4000 (16KB) on ALL `libsim_bridge_gdext*.so`
#      (non-fatal warning for stock Godot 4.4.1 0x1000 `libgodot_android.so` in dev;
#       hard failure under `--store-release`)
#   4. `llvm-readelf -d` ZERO `NEEDED` dependency on `libc++_shared.so`
#   5. ZERO `dump_dev_frame_inspection_json` symbol leak in release Android `.so`
#   6. Native Godot APK proof (`libgodot_android.so` + `libsim_bridge_gdext*.so`) &
#      `apkanalyzer manifest print` (`targetSdkVersion=36`, `appCategory=game`, `screenOrientation=sensorLandscape`)
#   7. PAD AAB hard caps: Base <= 160 MB, pixel_pack <= 220 MB, audio_pack <= 260 MB,
#      install-time <= 500 MB, Total <= 940 MB (+ `bundletool validate` when installed).

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

SO_PATHS=()
AAR_PATH=""
APK_PATH=""
AAB_PATH=""
STORE_RELEASE=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --so)
            SO_PATHS+=("$2")
            shift 2
            ;;
        --aar)
            AAR_PATH="$2"
            shift 2
            ;;
        --apk)
            APK_PATH="$2"
            shift 2
            ;;
        --aab)
            AAB_PATH="$2"
            shift 2
            ;;
        --store-release)
            STORE_RELEASE=1
            shift
            ;;
        *)
            echo "[verify-android] ERROR: unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

export PATH="$HOME/.cargo/bin:$PATH"

# Auto-locate Android SDK (/opt/android-sdk first, then /opt/android/sdk, $HOME/Android/Sdk) & NDK r28+ if not already exported
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$SDK_ROOT" || ! -d "$SDK_ROOT" ]]; then
    for candidate in "/opt/android-sdk" "/opt/android/sdk" "$HOME/Android/Sdk"; do
        if [[ -d "$candidate" ]]; then
            SDK_ROOT="$candidate"
            break
        fi
    done
fi
NDK_HOME="${ANDROID_NDK_HOME:-}"
if [[ ( -z "$NDK_HOME" || ! -d "$NDK_HOME" ) && -n "$SDK_ROOT" && -d "$SDK_ROOT/ndk" ]]; then
    NDK_HOME="$(find "$SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -n 1 || true)"
fi

# Locate llvm-readelf (preferred) or Rust sysroot llvm-readobj
READELF_CMD=()
if [[ -n "$NDK_HOME" ]]; then
    NDK_READELF="$(find "$NDK_HOME/toolchains/llvm/prebuilt" -maxdepth 3 -name llvm-readelf -type f 2>/dev/null | head -n 1 || true)"
    if [[ -n "$NDK_READELF" && -x "$NDK_READELF" ]]; then
        READELF_CMD=("$NDK_READELF")
    fi
fi
if [[ ${#READELF_CMD[@]} -eq 0 ]] && command -v llvm-readelf >/dev/null 2>&1; then
    READELF_CMD=("$(command -v llvm-readelf)")
fi
if [[ ${#READELF_CMD[@]} -eq 0 ]] && command -v rustc >/dev/null 2>&1; then
    SYSROOT="$(rustc --print sysroot)"
    HOST_TRIPLE="$(rustc -vV | awk '/^host:/ { print $2 }')"
    if [[ -x "$SYSROOT/lib/rustlib/$HOST_TRIPLE/bin/llvm-readobj" ]]; then
        READELF_CMD=("$SYSROOT/lib/rustlib/$HOST_TRIPLE/bin/llvm-readobj" "--elf-output-style=GNU")
    fi
fi
if [[ ${#READELF_CMD[@]} -eq 0 ]] && command -v readelf >/dev/null 2>&1; then
    READELF_CMD=("$(command -v readelf)")
fi

APKANALYZER_BIN=""
if command -v apkanalyzer >/dev/null 2>&1; then
    APKANALYZER_BIN="$(command -v apkanalyzer)"
elif [[ -n "$SDK_ROOT" && -x "$SDK_ROOT/cmdline-tools/latest/bin/apkanalyzer" ]]; then
    APKANALYZER_BIN="$SDK_ROOT/cmdline-tools/latest/bin/apkanalyzer"
fi

echo "=== [verify-android] Configuration & Preset Static Audit ==="

# 1. project.godot orientation=4 (`sensor_landscape`)
if ! grep -Eq '^[[:space:]]*window/handheld/orientation=4[[:space:]]*$' godot_client/project.godot; then
    echo "[verify-android] FAIL: godot_client/project.godot must set window/handheld/orientation=4 (sensor_landscape)" >&2
    exit 1
fi
echo "[verify-android] PASS: godot_client/project.godot enforces window/handheld/orientation=4"

# 2. export_presets.cfg immersive_mode=true & PAD exclusions
if [[ ! -f godot_client/export_presets.cfg ]]; then
    echo "[verify-android] FAIL: godot_client/export_presets.cfg is missing" >&2
    exit 1
fi
IMMERSIVE_COUNT="$(grep -Ec '^[[:space:]]*screen/immersive_mode=true[[:space:]]*$' godot_client/export_presets.cfg || true)"
if [[ "$IMMERSIVE_COUNT" -lt 2 ]]; then
    echo "[verify-android] FAIL: godot_client/export_presets.cfg must set screen/immersive_mode=true in BOTH APK and AAB presets (found $IMMERSIVE_COUNT)" >&2
    exit 1
fi
if ! grep -q 'assets_baked/pixel_packs/\*' godot_client/export_presets.cfg || ! grep -q 'assets_baked/audio_packs/\*' godot_client/export_presets.cfg; then
    echo "[verify-android] FAIL: PAD AAB preset must exclude assets_baked/pixel_packs/* and assets_baked/audio_packs/* from main.pck" >&2
    exit 1
fi
echo "[verify-android] PASS: godot_client/export_presets.cfg enforces screen/immersive_mode=true & PAD pack exclusions"

# 3. Manifest override & Kotlin compileOnly Godot dependency check
if ! grep -q 'android:appCategory="game"' godot_client/android/build/AndroidManifest.xml || \
   ! grep -q 'android:screenOrientation="sensorLandscape"' godot_client/android/build/AndroidManifest.xml; then
    echo "[verify-android] FAIL: godot_client/android/build/AndroidManifest.xml missing appCategory=\"game\" or screenOrientation=\"sensorLandscape\"" >&2
    exit 1
fi
if ! grep -Eq 'compileOnly\("org\.godotengine:godot:4\.4\.1\.stable"\)' android_plugin_kotlin/build.gradle.kts; then
    echo "[verify-android] FAIL: android_plugin_kotlin/build.gradle.kts must declare compileOnly(\"org.godotengine:godot:4.4.1.stable\")" >&2
    exit 1
fi
if grep -Eq '(implementation|api)\("org\.godotengine:godot:' android_plugin_kotlin/build.gradle.kts; then
    echo "[verify-android] FAIL: android_plugin_kotlin/build.gradle.kts MUST NOT use implementation/api for org.godotengine:godot" >&2
    exit 1
fi
echo "[verify-android] PASS: Manifest override & Kotlin compileOnly Godot policy verified"

verify_elf_binary() {
    local so_file="$1"
    local strict_16kb="$2"
    local check_no_dev_inspector="$3"
    local label="$4"

    if [[ ! -f "$so_file" ]]; then
        echo "[verify-android] FAIL: ELF binary not found: $so_file" >&2
        exit 1
    fi
    if [[ ${#READELF_CMD[@]} -eq 0 ]]; then
        echo "[verify-android] FAIL: no llvm-readelf / llvm-readobj / readelf binary found in PATH or NDK" >&2
        exit 1
    fi

    # 1. Check PT_LOAD Align >= 0x4000 (16384 bytes)
    local phdrs
    phdrs="$("${READELF_CMD[@]}" -l "$so_file")"
    local load_lines
    load_lines="$(printf '%s\n' "$phdrs" | awk '/^[[:space:]]*LOAD[[:space:]]/ { print $NF }')"
    if [[ -z "$load_lines" ]]; then
        echo "[verify-android] FAIL: no PT_LOAD segments parsed for $label ($so_file)" >&2
        exit 1
    fi

    local min_align_dec=999999999
    local align_tok
    for align_tok in $load_lines; do
        local dec_val
        dec_val=$((align_tok))
        if [[ "$dec_val" -lt "$min_align_dec" ]]; then
            min_align_dec="$dec_val"
        fi
    done

    local min_align_hex
    min_align_hex="$(printf '0x%x' "$min_align_dec")"
    if [[ "$min_align_dec" -lt 16384 ]]; then
        if [[ "$strict_16kb" -eq 1 ]]; then
            echo "[verify-android] FAIL: $label has PT_LOAD Align=$min_align_hex (< 0x4000 16KB requirement)" >&2
            exit 1
        else
            echo "[verify-android] WARN: $label has PT_LOAD Align=$min_align_hex (stock Godot 4.4.1 template). Acceptable ONLY for local ADB dev testing; use custom 16KB SCons libgodot_android.so or 16KB Godot release template for --store-release." >&2
        fi
    else
        echo "[verify-android] PASS: $label PT_LOAD min Align=$min_align_hex (>= 0x4000 16KB)"
    fi

    # 2. Check ZERO NEEDED libc++_shared.so & dev_inspector absence on project-compiled bridge binaries
    if [[ "$check_no_dev_inspector" -eq 1 ]]; then
        local dyn_out
        dyn_out="$("${READELF_CMD[@]}" -d "$so_file")"
        if printf '%s\n' "$dyn_out" | grep -Eq 'NEEDED.*libc\+\+_shared\.so'; then
            echo "[verify-android] FAIL: $label dynamically links forbidden libc++_shared.so!" >&2
            exit 1
        fi
        echo "[verify-android] PASS: $label has 0 NEEDED dependency on libc++_shared.so"

        if strings "$so_file" | grep -q "dump_dev_frame_inspection_json"; then
            echo "[verify-android] FAIL: $label leaked dev_inspector symbol 'dump_dev_frame_inspection_json'!" >&2
            exit 1
        fi
        echo "[verify-android] PASS: $label excludes dev_inspector (default = [] release clean)"
    fi
}

# 4. Verify any explicitly passed .so files
for so in "${SO_PATHS[@]}"; do
    verify_elf_binary "$so" 1 1 "$(basename "$so")"
done

# 5. Verify Kotlin .aar (if provided)
if [[ -n "$AAR_PATH" ]]; then
    if [[ ! -f "$AAR_PATH" ]]; then
        echo "[verify-android] FAIL: Kotlin .aar not found: $AAR_PATH" >&2
        exit 1
    fi
    TMP_AAR="$(mktemp -d)"
    trap 'rm -rf "$TMP_AAR"' EXIT
    unzip -q "$AAR_PATH" classes.jar -d "$TMP_AAR"
    JAR_LIST="$(unzip -Z1 "$TMP_AAR/classes.jar")"
    if ! printf '%s\n' "$JAR_LIST" | grep -q '^com/ironhorizon/plugin/IronHorizonAndroidPlugin\.class$'; then
        echo "[verify-android] FAIL: IronHorizonAndroidPlugin.class missing from $AAR_PATH" >&2
        exit 1
    fi
    if printf '%s\n' "$JAR_LIST" | grep -q '^org/godotengine/godot/'; then
        echo "[verify-android] FAIL: Godot runtime classes leaked into $AAR_PATH (must be compileOnly!)" >&2
        exit 1
    fi
    echo "[verify-android] PASS: Kotlin .aar verified (IronHorizonAndroidPlugin present, 0 duplicated org.godotengine classes)"
    rm -rf "$TMP_AAR"
    trap - EXIT
fi

# 6. Verify native Godot .apk (if provided)
if [[ -n "$APK_PATH" ]]; then
    if [[ ! -f "$APK_PATH" ]]; then
        echo "[verify-android] FAIL: APK not found: $APK_PATH" >&2
        exit 1
    fi
    echo "=== [verify-android] Auditing Native Godot APK: $APK_PATH ==="
    APK_ENTRIES="$(unzip -Z1 "$APK_PATH")"
    if ! printf '%s\n' "$APK_ENTRIES" | grep -q '^lib/arm64-v8a/libgodot_android\.so$'; then
        echo "[verify-android] FAIL: APK missing lib/arm64-v8a/libgodot_android.so (non-Godot substitute apps are strictly forbidden!)" >&2
        exit 1
    fi
    BRIDGE_SOS="$(printf '%s\n' "$APK_ENTRIES" | grep -E '^lib/arm64-v8a/libsim_bridge_gdext.*\.so$' || true)"
    if [[ -z "$BRIDGE_SOS" ]]; then
        echo "[verify-android] FAIL: APK missing lib/arm64-v8a/libsim_bridge_gdext*.so" >&2
        exit 1
    fi

    TMP_APK="$(mktemp -d)"
    trap 'rm -rf "$TMP_APK"' EXIT
    unzip -q "$APK_PATH" 'lib/arm64-v8a/*.so' -d "$TMP_APK"
    verify_elf_binary "$TMP_APK/lib/arm64-v8a/libgodot_android.so" "$STORE_RELEASE" 0 "APK:libgodot_android.so"
    for rel_so in $BRIDGE_SOS; do
        verify_elf_binary "$TMP_APK/$rel_so" 1 1 "APK:$(basename "$rel_so")"
    done

    if printf '%s\n' "$APK_ENTRIES" | grep -q '^lib/x86_64/'; then
        if ! printf '%s\n' "$APK_ENTRIES" | grep -q '^lib/x86_64/libgodot_android\.so$'; then
            echo "[verify-android] FAIL: APK has lib/x86_64/ but is missing lib/x86_64/libgodot_android.so" >&2
            exit 1
        fi
        X64_BRIDGE_SOS="$(printf '%s\n' "$APK_ENTRIES" | grep -E '^lib/x86_64/libsim_bridge_gdext.*\.so$' || true)"
        if [[ -z "$X64_BRIDGE_SOS" ]]; then
            echo "[verify-android] FAIL: APK has lib/x86_64/ but is missing lib/x86_64/libsim_bridge_gdext*.so" >&2
            exit 1
        fi
        unzip -q "$APK_PATH" 'lib/x86_64/*.so' -d "$TMP_APK"
        verify_elf_binary "$TMP_APK/lib/x86_64/libgodot_android.so" "$STORE_RELEASE" 0 "APK:x86_64/libgodot_android.so"
        for rel_so in $X64_BRIDGE_SOS; do
            verify_elf_binary "$TMP_APK/$rel_so" 1 1 "APK:x86_64/$(basename "$rel_so")"
        done
    fi

    if [[ -n "$APKANALYZER_BIN" ]]; then
        MANIFEST_XML="$("$APKANALYZER_BIN" manifest print "$APK_PATH")"
        if ! printf '%s\n' "$MANIFEST_XML" | grep -Eq 'targetSdkVersion="36"'; then
            echo "[verify-android] FAIL: APK manifest targetSdkVersion is not 36" >&2
            exit 1
        fi
        if ! printf '%s\n' "$MANIFEST_XML" | grep -Eq 'android:appCategory="(game|0x0|0)"'; then
            echo "[verify-android] FAIL: APK manifest missing android:appCategory=\"game\"" >&2
            exit 1
        fi
        if ! printf '%s\n' "$MANIFEST_XML" | grep -Eq 'android:screenOrientation="(sensorLandscape|userLandscape|6|0x6|11|0xb)"'; then
            echo "[verify-android] FAIL: APK manifest missing landscape sensor orientation (sensorLandscape/userLandscape)" >&2
            exit 1
        fi
        if ! printf '%s\n' "$MANIFEST_XML" | python3 -c '
import sys, xml.etree.ElementTree as ET
NS = "{http://schemas.android.com/apk/res/android}"
root = ET.fromstring(sys.stdin.read())
for elem in root.findall("uses-feature"):
    name = elem.attrib.get(NS + "name") or elem.attrib.get("android:name")
    req = elem.attrib.get(NS + "required") or elem.attrib.get("android:required")
    if name == "android.hardware.vulkan.version" and req in ("true", "-1", "0xffffffff"):
        print(f"[verify-android] FAIL: APK manifest has android.hardware.vulkan.version with android:required={req!r} (must be false)", file=sys.stderr)
        sys.exit(1)
'; then
            exit 1
        fi
        echo "[verify-android] PASS: apkanalyzer manifest verified (targetSdkVersion=36, appCategory=game, landscape sensorOrientation, vulkan.version not required)"
    else
        echo "[verify-android] WARN: apkanalyzer not found in PATH or ANDROID_SDK_ROOT; skipped binary APK manifest dump" >&2
    fi

    APK_SIZE_BYTES="$(stat -c%s "$APK_PATH")"
    echo "[verify-android] PASS: APK size = $((APK_SIZE_BYTES / 1024 / 1024)) MiB ($APK_SIZE_BYTES bytes)"
    rm -rf "$TMP_APK"
    trap - EXIT
fi

# 7. Verify Play Asset Delivery .aab (if provided)
if [[ -n "$AAB_PATH" ]]; then
    if [[ ! -f "$AAB_PATH" ]]; then
        echo "[verify-android] FAIL: AAB not found: $AAB_PATH" >&2
        exit 1
    fi
    echo "=== [verify-android] Auditing Play Asset Delivery AAB: $AAB_PATH ==="
    AAB_ENTRIES="$(unzip -Z1 "$AAB_PATH")"
    if ! printf '%s\n' "$AAB_ENTRIES" | grep -q '^base/lib/arm64-v8a/libgodot_android\.so$'; then
        echo "[verify-android] FAIL: AAB missing base/lib/arm64-v8a/libgodot_android.so" >&2
        exit 1
    fi
    AAB_BRIDGE_SOS="$(printf '%s\n' "$AAB_ENTRIES" | grep -E '^base/lib/arm64-v8a/libsim_bridge_gdext.*\.so$' || true)"
    if [[ -z "$AAB_BRIDGE_SOS" ]]; then
        echo "[verify-android] FAIL: AAB missing base/lib/arm64-v8a/libsim_bridge_gdext*.so" >&2
        exit 1
    fi
    if printf '%s\n' "$AAB_ENTRIES" | grep -Eq '^base/assets/assets_baked/(pixel_packs|audio_packs)/'; then
        echo "[verify-android] FAIL: AAB base module illegally bundles pixel_packs or audio_packs (must be external PAD .pck modules)" >&2
        exit 1
    fi

    TMP_AAB="$(mktemp -d)"
    trap 'rm -rf "$TMP_AAB"' EXIT
    unzip -q "$AAB_PATH" 'base/lib/arm64-v8a/*.so' -d "$TMP_AAB"
    verify_elf_binary "$TMP_AAB/base/lib/arm64-v8a/libgodot_android.so" "$STORE_RELEASE" 0 "AAB:libgodot_android.so"
    for rel_so in $AAB_BRIDGE_SOS; do
        verify_elf_binary "$TMP_AAB/$rel_so" 1 1 "AAB:$(basename "$rel_so")"
    done

    # Enforce strict PAD storage budgets (Base <= 160 MB, pixel <= 220 MB, audio <= 260 MB, install-time <= 500 MB, total <= 940 MB)
    python3 - "$AAB_PATH" <<'PYEOF'
import sys, zipfile

aab_path = sys.argv[1]
caps = {
    "base": 160 * 1024 * 1024,
    "pad_pixel_pack": 220 * 1024 * 1024,
    "pad_audio_pack": 260 * 1024 * 1024,
    "install_time": 500 * 1024 * 1024,
    "total": 940 * 1024 * 1024,
}
sizes = {}
total = 0
with zipfile.ZipFile(aab_path, "r") as zf:
    for info in zf.infolist():
        top = info.filename.split("/", 1)[0]
        sizes[top] = sizes.get(top, 0) + info.compress_size
        total += info.compress_size

base_sz = sizes.get("base", 0)
px_sz = sizes.get("pad_pixel_pack", 0)
au_sz = sizes.get("pad_audio_pack", 0)
install_sz = px_sz + au_sz

def mb(n):
    return n / (1024.0 * 1024.0)

print(
    f"[verify-android] PAD Sizes: base={mb(base_sz):.2f}MB (<=160), "
    f"pad_pixel_pack={mb(px_sz):.2f}MB (<=220), pad_audio_pack={mb(au_sz):.2f}MB (<=260), "
    f"install-time={mb(install_sz):.2f}MB (<=500), total={mb(total):.2f}MB (<=940)"
)

errors = []
if base_sz > caps["base"]:
    errors.append(f"base {mb(base_sz):.2f}MB > 160MB")
if px_sz > caps["pad_pixel_pack"]:
    errors.append(f"pad_pixel_pack {mb(px_sz):.2f}MB > 220MB")
if au_sz > caps["pad_audio_pack"]:
    errors.append(f"pad_audio_pack {mb(au_sz):.2f}MB > 260MB")
if install_sz > caps["install_time"]:
    errors.append(f"install-time {mb(install_sz):.2f}MB > 500MB")
if total > caps["total"]:
    errors.append(f"total {mb(total):.2f}MB > 940MB")

if errors:
    print("[verify-android] FAIL: PAD budget exceeded: " + ", ".join(errors), file=sys.stderr)
    sys.exit(1)
PYEOF

    if command -v bundletool >/dev/null 2>&1; then
        bundletool validate --bundle="$AAB_PATH"
        echo "[verify-android] PASS: bundletool validate succeeded"
    else
        echo "[verify-android] WARN: bundletool not installed; validated PAD budgets directly via zip container inspection" >&2
    fi

    rm -rf "$TMP_AAB"
    trap - EXIT
fi

echo "[verify-android] ALL CHECKS PASSED"
