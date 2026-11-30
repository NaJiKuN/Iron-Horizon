#!/usr/bin/env bash
set -euo pipefail

# Hydrates Godot 4.4.1-stable android_source.zip into gitignored
# `godot_client/android/build_staged/` with Iron Horizon v4.2 overrides:
#   - Gradle 8.11.1 + AGP 8.9.1 + compileSdk 36 + minSdk 26 + targetSdk 36 + NDK r28c
#   - Accepts JDK 17 or JDK 21 while compiling JVM 17 bytecode
#   - Uncompressed 16KB jniLibs packaging (`useLegacyPackaging = false`)
#   - Optional Play Asset Delivery modules (`--pad`)
#   - Configures Godot editor_settings-4.tres Android SDK, JDK, and ephemeral debug.keystore

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ENABLE_PAD=0
for arg in "$@"; do
    case "$arg" in
        --pad) ENABLE_PAD=1 ;;
        *) echo "[prepare-android] unknown arg: $arg" >&2; exit 2 ;;
    esac
done

TEMPLATE_ZIP="$HOME/.local/share/godot/export_templates/4.4.1.stable/android_source.zip"
if [[ ! -f "$TEMPLATE_ZIP" ]]; then
    echo "[prepare-android] ERROR: Godot 4.4.1 android_source.zip not found at $TEMPLATE_ZIP" >&2
    exit 1
fi

SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-/opt/android/sdk}}"
JAVA_HOME_DETECTED="${JAVA_HOME:-}"
if [[ -z "$JAVA_HOME_DETECTED" ]]; then
    if [[ -d "/usr/lib/jvm/java-17-openjdk-amd64" ]]; then
        JAVA_HOME_DETECTED="/usr/lib/jvm/java-17-openjdk-amd64"
    elif [[ -d "/usr/lib/jvm/temurin-21-jdk-amd64" ]]; then
        JAVA_HOME_DETECTED="/usr/lib/jvm/temurin-21-jdk-amd64"
    else
        JAVA_HOME_DETECTED="$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")"
    fi
fi

STAGED="godot_client/android/build_staged/build"
rm -rf "godot_client/android/build_staged"
mkdir -p "$STAGED"
touch "godot_client/android/build_staged/.gdignore"
unzip -q -o "$TEMPLATE_ZIP" -d "$STAGED"

# Copy PAD modules, overlay & Android plugins from tracked `godot_client/android/`
cp godot_client/android/build/pad_overlay.gradle "$STAGED/pad_overlay.gradle"
cp -r godot_client/android/build/pad_pixel_pack "$STAGED/"
cp -r godot_client/android/build/pad_audio_pack "$STAGED/"
cp -r godot_client/android/build/pad_expansion_v11 "$STAGED/"
if [[ -d godot_client/android/plugins ]]; then
    mkdir -p "godot_client/android/build_staged/plugins"
    cp -r godot_client/android/plugins/. "godot_client/android/build_staged/plugins/"
fi

# Patch Gradle wrapper -> 8.11.1, AGP -> 8.9.1, SDK -> 36/26/36, JDK 17/21 support, 16KB packaging, PAD
python3 - "$STAGED" "$ENABLE_PAD" <<'PYEOF'
import os, re, sys

staged = sys.argv[1]
enable_pad = sys.argv[2] == "1"

# 1. gradle-wrapper.properties -> Gradle 8.11.1
wp = os.path.join(staged, "gradle", "wrapper", "gradle-wrapper.properties")
if os.path.exists(wp):
    with open(wp, "r", encoding="utf-8") as f:
        txt = f.read()
    txt = re.sub(r"gradle-[0-9.]+-bin\.zip", "gradle-8.11.1-bin.zip", txt)
    with open(wp, "w", encoding="utf-8") as f:
        f.write(txt)

# 2. config.gradle -> AGP 8.9.1, compileSdk 36, minSdk 26, targetSdk 36, buildTools 36.0.0, NDK 28.2.13676358
cg = os.path.join(staged, "config.gradle")
with open(cg, "r", encoding="utf-8") as f:
    txt = f.read()
txt = re.sub(r"androidGradlePlugin\s*:\s*'[^']+'", "androidGradlePlugin: '8.9.1'", txt)
txt = re.sub(r"compileSdk\s*:\s*\d+", "compileSdk         : 36", txt)
txt = re.sub(r"minSdk\s*:\s*\d+", "minSdk             : 26", txt)
txt = re.sub(r"targetSdk\s*:\s*\d+", "targetSdk          : 36", txt)
txt = re.sub(r"buildTools\s*:\s*'[^']+'", "buildTools         : '36.0.0'", txt)
txt = re.sub(r"kotlinVersion\s*:\s*'[^']+'", "kotlinVersion      : '2.1.20'", txt)
txt = re.sub(r"ndkVersion\s*:\s*'[^']+'", "ndkVersion         : '28.2.13676358'", txt)
with open(cg, "w", encoding="utf-8") as f:
    f.write(txt)

# 3. build.gradle -> accept JDK >= 17 (JDK 17 or JDK 21) + apply pad_overlay.gradle
bg = os.path.join(staged, "build.gradle")
with open(bg, "r", encoding="utf-8") as f:
    txt = f.read()
txt = txt.replace(
    "if (JavaVersion.current() != versions.javaVersion)",
    "if (JavaVersion.current() < versions.javaVersion)",
)
# Ensure jniLibs uncompressed for 16KB alignment and optional PAD assetPacks
overlay_block = """
// IRON HORIZON v4.2 16KB & PAD overlay
android {
    packagingOptions {
        jniLibs {
            useLegacyPackaging = false
        }
    }
"""
if enable_pad:
    overlay_block += '    assetPacks = [":pad_pixel_pack", ":pad_audio_pack", ":pad_expansion_v11"]\n'
overlay_block += "}\n"
txt = txt + "\n" + overlay_block
with open(bg, "w", encoding="utf-8") as f:
    f.write(txt)

# 4. settings.gradle -> include PAD modules when enabled
sg = os.path.join(staged, "settings.gradle")
if os.path.exists(sg):
    with open(sg, "r", encoding="utf-8") as f:
        txt = f.read()
else:
    txt = ""
if enable_pad:
    for mod in ["pad_pixel_pack", "pad_audio_pack", "pad_expansion_v11"]:
        inc = f"include ':{mod}'"
        if inc not in txt:
            txt += f"\n{inc}\n"
    with open(sg, "w", encoding="utf-8") as f:
        f.write(txt)

# 5. AndroidManifest.xml -> guarantee appCategory="game" & screenOrientation="sensorLandscape"
am = os.path.join(staged, "AndroidManifest.xml")
with open(am, "r", encoding="utf-8") as f:
    txt = f.read()
txt = txt.replace('android:screenOrientation="landscape"', 'android:screenOrientation="sensorLandscape"')
if 'android:appCategory="game"' not in txt:
    txt = txt.replace('<application', '<application android:appCategory="game"', 1)
with open(am, "w", encoding="utf-8") as f:
    f.write(txt)
PYEOF

# Ensure local ephemeral debug keystore exists (NEVER committed to git!)
KEYSTORE_PATH="/tmp/iron_horizon_debug.keystore"
if [[ ! -f "$KEYSTORE_PATH" ]]; then
    keytool -genkey -v -keystore "$KEYSTORE_PATH" \
        -storepass android -alias androiddebugkey -keypass android \
        -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=Android Debug,O=IronHorizon,C=US" >/dev/null 2>&1
fi

# Configure Godot 4.4 editor settings for headless Android Gradle export
EDITOR_CFG_DIR="$HOME/.config/godot"
mkdir -p "$EDITOR_CFG_DIR"
cat > "$EDITOR_CFG_DIR/editor_settings-4.tres" <<EOF
[gd_resource type="EditorSettings" format=3]

[resource]
export/android/android_sdk_path = "$SDK_ROOT"
export/android/java_sdk_path = "$JAVA_HOME_DETECTED"
export/android/debug_keystore = "$KEYSTORE_PATH"
export/android/debug_keystore_user = "androiddebugkey"
export/android/debug_keystore_pass = "android"
EOF

chmod +x "$STAGED/gradlew"
printf '4.4.1.stable\n' > "godot_client/android/build_staged/.build_version"
printf '4.4.1.stable\n' > "$STAGED/.build_version"
touch "$STAGED/.gdignore"
echo "[prepare-android] Staged Godot 4.4.1 Gradle build (AGP 8.9.1 / SDK 36 / PAD=$ENABLE_PAD) at $STAGED"
