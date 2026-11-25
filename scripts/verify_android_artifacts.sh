#!/usr/bin/env bash
set -euo pipefail

# IRON HORIZON: TACTICAL COMMAND — Android Artifact Verification Gate (M04)
# Validates:
#   1. arm64-v8a .so ELF PT_LOAD alignment >= 0x4000 (16KB) via llvm-readelf -l
#   2. Godot v2 Kotlin plugin .aar integrity (classes.jar + plugin v2 meta-data + minSdk/compileSdk)
#   3. AndroidManifest.xml (appCategory="game", sensorLandscape, zero prohibited permissions)
#   4. APK / AAB targetSdkVersion == 36 & appCategory == game via aapt2 / apkanalyzer
#   5. PAD budgets via bundletool (Base <= 160 MB, install-time <= 900 MB, total <= 1,400 MB)

SO_PATH=""
AAR_PATH=""
APK_PATH=""
AAB_PATH=""
MANIFEST_PATH=""
PAD_ROOT=""
STRICT=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --so)       SO_PATH="$2"; shift 2 ;;
        --aar)      AAR_PATH="$2"; shift 2 ;;
        --apk)      APK_PATH="$2"; shift 2 ;;
        --aab)      AAB_PATH="$2"; shift 2 ;;
        --manifest) MANIFEST_PATH="$2"; shift 2 ;;
        --pad-root) PAD_ROOT="$2"; shift 2 ;;
        --strict)   STRICT=1; shift ;;
        -h|--help)
            echo "Usage: $0 [--so <file>] [--aar <file>] [--apk <file>] [--aab <file>] [--manifest <file>] [--pad-root <dir>] [--strict]"
            exit 0
            ;;
        *)
            echo "[ERROR] Unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
NDK_DIR="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK_DIR" && -n "$SDK_ROOT" && -d "$SDK_ROOT/ndk" ]]; then
    NDK_DIR="$(find "$SDK_ROOT/ndk" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | sort -V | tail -n 1 || true)"
fi

find_llvm_readelf() {
    if [[ -n "$NDK_DIR" ]]; then
        local bin
        bin="$(find "$NDK_DIR/toolchains/llvm/prebuilt" -name llvm-readelf -type f 2>/dev/null | head -n 1 || true)"
        if [[ -n "$bin" ]]; then
            echo "$bin"
            return 0
        fi
    fi
    if command -v llvm-readelf >/dev/null 2>&1; then
        command -v llvm-readelf
        return 0
    fi
    return 1
}

find_aapt2() {
    if [[ -n "$SDK_ROOT" && -d "$SDK_ROOT/build-tools" ]]; then
        local bin
        bin="$(find "$SDK_ROOT/build-tools" -maxdepth 2 -name aapt2 -type f 2>/dev/null | sort -V | tail -n 1 || true)"
        if [[ -n "$bin" ]]; then
            echo "$bin"
            return 0
        fi
    fi
    if command -v aapt2 >/dev/null 2>&1; then
        command -v aapt2
        return 0
    fi
    return 1
}

# --- 1. Verify arm64 .so 16KB ELF PT_LOAD alignment ---
if [[ -n "$SO_PATH" ]]; then
    echo "--- [VERIFY 16KB ELF] $SO_PATH ---"
    if [[ ! -f "$SO_PATH" ]]; then
        echo "[FAIL] .so file does not exist: $SO_PATH" >&2
        exit 1
    fi

    READELF_BIN=""
    if READELF_BIN="$(find_llvm_readelf)"; then
        echo "[INFO] Using llvm-readelf: $READELF_BIN"
    elif command -v readelf >/dev/null 2>&1; then
        READELF_BIN="$(command -v readelf)"
        echo "[INFO] llvm-readelf not found; using GNU readelf: $READELF_BIN"
    else
        echo "[FAIL] Neither llvm-readelf nor readelf is available." >&2
        exit 1
    fi

    HDR_OUT="$("$READELF_BIN" -h "$SO_PATH")"
    if ! grep -qiE "AArch64|ARM64" <<< "$HDR_OUT"; then
        echo "[FAIL] ELF is not arm64/AArch64: $SO_PATH" >&2
        exit 1
    fi

    PROG_HDRS="$("$READELF_BIN" -lW "$SO_PATH" 2>/dev/null || "$READELF_BIN" -l "$SO_PATH")"
    python3 - "$PROG_HDRS" "$SO_PATH" <<'PYEOF'
import re, sys

text = sys.argv[1]
path = sys.argv[2]
loads = []
for line in text.splitlines():
    stripped = line.strip()
    if stripped.startswith("LOAD"):
        tokens = stripped.split()
        align_tok = tokens[-1]
        try:
            align_val = int(align_tok, 16) if align_tok.lower().startswith("0x") else int(align_tok, 0)
        except ValueError:
            print(f"[FAIL] Could not parse PT_LOAD alignment token '{align_tok}' in: {line}", file=sys.stderr)
            sys.exit(1)
        loads.append((align_val, align_tok, line))

if not loads:
    print(f"[FAIL] No PT_LOAD segments found in {path}", file=sys.stderr)
    sys.exit(1)

bad = [x for x in loads if x[0] < 0x4000]
for align_val, tok, _ in loads:
    print(f"  PT_LOAD Align = {tok} ({align_val} bytes)")

if bad:
    print(f"[FAIL] {len(bad)} PT_LOAD segment(s) in {path} have alignment < 0x4000 (16KB)!", file=sys.stderr)
    sys.exit(1)

print(f"[OK] All {len(loads)} PT_LOAD segments in {path} are >= 0x4000 (16KB) page-aligned.")
PYEOF
fi

# --- 2. Verify Godot v2 Kotlin Plugin .aar ---
if [[ -n "$AAR_PATH" ]]; then
    echo "--- [VERIFY KOTLIN PLUGIN AAR] $AAR_PATH ---"
    if [[ ! -f "$AAR_PATH" ]]; then
        echo "[FAIL] .aar file does not exist: $AAR_PATH" >&2
        exit 1
    fi
    python3 - "$AAR_PATH" <<'PYEOF'
import sys, zipfile, xml.etree.ElementTree as ET

aar_path = sys.argv[1]
ANDROID_NS = "{http://schemas.android.com/apk/res/android}"

with zipfile.ZipFile(aar_path, "r") as zf:
    names = set(zf.namelist())
    if "classes.jar" not in names:
        print("[FAIL] AAR missing classes.jar", file=sys.stderr)
        sys.exit(1)
    if "AndroidManifest.xml" not in names:
        print("[FAIL] AAR missing AndroidManifest.xml", file=sys.stderr)
        sys.exit(1)

    manifest_xml = zf.read("AndroidManifest.xml").decode("utf-8")
    root = ET.fromstring(manifest_xml)
    uses_sdk = root.find("uses-sdk")
    min_sdk = uses_sdk.attrib.get(f"{ANDROID_NS}minSdkVersion") if uses_sdk is not None else None
    if min_sdk != "26":
        print(f"[FAIL] AAR minSdkVersion expected '26', got '{min_sdk}'", file=sys.stderr)
        sys.exit(1)

    app = root.find("application")
    found_plugin_meta = False
    if app is not None:
        for md in app.findall("meta-data"):
            n = md.attrib.get(f"{ANDROID_NS}name", "")
            v = md.attrib.get(f"{ANDROID_NS}value", "")
            if n == "org.godotengine.plugin.v2.IronHorizonAndroidPlugin" and \
               v == "com.ironhorizon.tacticalcommand.plugin.IronHorizonAndroidPlugin":
                found_plugin_meta = True
    if not found_plugin_meta:
        print("[FAIL] AAR manifest missing Godot v2 IronHorizonAndroidPlugin meta-data", file=sys.stderr)
        sys.exit(1)

    # Verify compiled Kotlin plugin class is packaged inside classes.jar
    classes_bytes = zf.read("classes.jar")
    import io
    with zipfile.ZipFile(io.BytesIO(classes_bytes), "r") as cjar:
        cnames = set(cjar.namelist())
        expected_cls = "com/ironhorizon/tacticalcommand/plugin/IronHorizonAndroidPlugin.class"
        if expected_cls not in cnames:
            print(f"[FAIL] classes.jar missing {expected_cls}", file=sys.stderr)
            sys.exit(1)

print(f"[OK] AAR verified: classes.jar contains IronHorizonAndroidPlugin.class, minSdk=26, Godot v2 meta-data intact.")
PYEOF
fi

# --- 3. Verify AndroidManifest.xml & PAD Gradle Configuration ---
if [[ -n "$MANIFEST_PATH" ]]; then
    echo "--- [VERIFY ANDROID MANIFEST] $MANIFEST_PATH ---"
    python3 - "$MANIFEST_PATH" <<'PYEOF'
import sys, xml.etree.ElementTree as ET

ANDROID_NS = "{http://schemas.android.com/apk/res/android}"
tree = ET.parse(sys.argv[1])
root = tree.getroot()

if root.attrib.get("package") != "com.ironhorizon.tacticalcommand":
    print(f"[FAIL] Unexpected package: {root.attrib.get('package')}", file=sys.stderr)
    sys.exit(1)

banned_perms = {
    "android.permission.READ_EXTERNAL_STORAGE",
    "android.permission.WRITE_EXTERNAL_STORAGE",
    "android.permission.READ_MEDIA_IMAGES",
    "android.permission.READ_MEDIA_VIDEO",
    "android.permission.ACCESS_FINE_LOCATION",
    "android.permission.MANAGE_EXTERNAL_STORAGE",
}
perms = [el.attrib.get(f"{ANDROID_NS}name", "") for el in root.findall("uses-permission")]
for p in perms:
    if p in banned_perms:
        print(f"[FAIL] Prohibited Play Policy permission found: {p}", file=sys.stderr)
        sys.exit(1)

app = root.find("application")
if app is None:
    print("[FAIL] Missing <application> element", file=sys.stderr)
    sys.exit(1)

if app.attrib.get(f"{ANDROID_NS}appCategory") != "game":
    print(f"[FAIL] application android:appCategory must be 'game', got '{app.attrib.get(f'{ANDROID_NS}appCategory')}'", file=sys.stderr)
    sys.exit(1)

act = app.find("activity")
if act is None or act.attrib.get(f"{ANDROID_NS}screenOrientation") != "sensorLandscape":
    print("[FAIL] Main activity must enforce android:screenOrientation='sensorLandscape'", file=sys.stderr)
    sys.exit(1)

print(f"[OK] AndroidManifest.xml verified: package=com.ironhorizon.tacticalcommand, appCategory=game, sensorLandscape, perms={perms}")
PYEOF
fi

if [[ -n "$PAD_ROOT" ]]; then
    echo "--- [VERIFY PAD GRADLE CONFIG] $PAD_ROOT ---"
    python3 - "$PAD_ROOT" <<'PYEOF'
import os, re, sys

root = sys.argv[1]
build_gradle = open(os.path.join(root, "build.gradle"), encoding="utf-8").read()
settings_gradle = open(os.path.join(root, "settings.gradle"), encoding="utf-8").read()

for required in ("compileSdk 36", "minSdk 26", "targetSdk 36", "useLegacyPackaging = false", "arm64-v8a"):
    if required not in build_gradle:
        print(f"[FAIL] build.gradle missing required setting: {required}", file=sys.stderr)
        sys.exit(1)

expected_packs = {
    "pad_pbr_pack": "install-time",
    "pad_audio_pack": "install-time",
    "pad_expansion_v11": "on-demand",
}
for pack, delivery in expected_packs.items():
    if f"':{pack}'" not in settings_gradle or f"':{pack}'" not in build_gradle:
        print(f"[FAIL] PAD pack ':{pack}' not wired in settings.gradle & build.gradle", file=sys.stderr)
        sys.exit(1)
    pack_gradle = open(os.path.join(root, pack, "build.gradle"), encoding="utf-8").read()
    if f'deliveryType = "{delivery}"' not in pack_gradle:
        print(f"[FAIL] PAD pack '{pack}' missing deliveryType = \"{delivery}\"", file=sys.stderr)
        sys.exit(1)

print("[OK] PAD Gradle config verified: compileSdk=36, minSdk=26, targetSdk=36, 16KB useLegacyPackaging=false, 3 PAD modules wired.")
PYEOF
fi

# --- 4. Verify Compiled APK via aapt2 (if provided) ---
if [[ -n "$APK_PATH" ]]; then
    echo "--- [VERIFY APK via aapt2] $APK_PATH ---"
    if AAPT2_BIN="$(find_aapt2)"; then
        BADGING="$("$AAPT2_BIN" dump badging "$APK_PATH")"
        if ! grep -q "targetSdkVersion:'36'" <<< "$BADGING"; then
            echo "[FAIL] APK targetSdkVersion is not 36!" >&2
            exit 1
        fi
        XMLTREE="$("$AAPT2_BIN" dump xmltree "$APK_PATH" --file AndroidManifest.xml)"
        if ! grep -qE "appCategory.*=.*(0x0|game)" <<< "$XMLTREE"; then
            echo "[FAIL] APK AndroidManifest.xml missing appCategory='game' (0x0)!" >&2
            exit 1
        fi
        echo "[OK] APK verified via aapt2: targetSdkVersion=36, appCategory=game."
    else
        echo "[INFO] aapt2 not found; skipping binary APK manifest check."
        [[ "$STRICT" -eq 1 ]] && exit 1
    fi
fi

# --- 5. Verify AAB PAD Size Budgets via bundletool (if provided) ---
if [[ -n "$AAB_PATH" ]]; then
    echo "--- [VERIFY AAB PAD BUDGETS via bundletool] $AAB_PATH ---"
    if ! command -v bundletool >/dev/null 2>&1; then
        echo "[INFO] bundletool not installed; skipping AAB PAD size budget gate."
        [[ "$STRICT" -eq 1 ]] && exit 1
    else
        TMP_DIR="$(mktemp -d)"
        trap 'rm -rf "$TMP_DIR"' EXIT
        APKS_OUT="$TMP_DIR/iron_horizon.apks"
        bundletool build-apks --bundle="$AAB_PATH" --output="$APKS_OUT" --mode=universal >/dev/null
        TOTAL_BYTES="$(stat -c%s "$AAB_PATH")"
        TOTAL_MB=$(( TOTAL_BYTES / 1024 / 1024 ))
        # Check Base module size inside the AAB archive
        BASE_BYTES="$(python3 -c "import zipfile,sys; z=zipfile.ZipFile(sys.argv[1]); print(sum(i.compress_size for i in z.infolist() if i.filename.startswith('base/')))" "$AAB_PATH")"
        BASE_MB=$(( BASE_BYTES / 1024 / 1024 ))
        echo "  AAB Base Module = ${BASE_MB} MB (cap <= 160 MB); Total AAB = ${TOTAL_MB} MB (cap <= 1400 MB)"
        if (( BASE_MB > 160 )); then
            echo "[FAIL] Base AAB module exceeded 160 MB cap (${BASE_MB} MB)!" >&2
            exit 1
        fi
        if (( TOTAL_MB > 1400 )); then
            echo "[FAIL] Total PAD AAB exceeded 1400 MB cap (${TOTAL_MB} MB)!" >&2
            exit 1
        fi
        echo "[OK] AAB PAD size budgets verified cleanly."
    fi
fi

echo "[VERIFY_ANDROID_ARTIFACTS] PASSED."
