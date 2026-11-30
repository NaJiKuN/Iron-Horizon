#!/usr/bin/env bash
set -euo pipefail

# Hydrates Godot 4.4.1-stable android_source.zip into gitignored
# `godot_client/android/build_staged/` with Iron Horizon v4.2 overrides:
#   - Gradle 8.11.1 + AGP 8.9.1 + compileSdk 36 + minSdk 26 + targetSdk 36 + NDK r28c
#   - Accepts JDK 17 or JDK 21 while compiling JVM 17 bytecode
#   - Uncompressed 16KB jniLibs packaging (`useLegacyPackaging = false`) via `pad_overlay.gradle`
#   - Optional Play Asset Delivery modules (`--pad`)
#   - SwiftShader Vulkan (`pastel`/`swiftshader`) automatic GLES3 compatibility fallback in `GodotApp.java`
#   - Updates Godot `editor_settings-4.4.tres` & `editor_settings-4.tres` non-destructively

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

SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$SDK_ROOT" || ! -d "$SDK_ROOT" ]]; then
    for candidate in "/opt/android-sdk" "/opt/android/sdk" "$HOME/Android/Sdk"; do
        if [[ -d "$candidate" ]]; then
            SDK_ROOT="$candidate"
            break
        fi
    done
fi
if [[ -z "$SDK_ROOT" || ! -d "$SDK_ROOT" ]]; then
    echo "[prepare-android] ERROR: Android SDK not found (checked ANDROID_SDK_ROOT, ANDROID_HOME, /opt/android-sdk, /opt/android/sdk, \$HOME/Android/Sdk)" >&2
    exit 1
fi
export ANDROID_SDK_ROOT="$SDK_ROOT"
export ANDROID_HOME="${ANDROID_HOME:-$SDK_ROOT}"

JAVA_HOME_DETECTED="${JAVA_HOME:-}"
if [[ -z "$JAVA_HOME_DETECTED" || ! -d "$JAVA_HOME_DETECTED" ]]; then
    for jdk_dir in "/usr/lib/jvm/java-17-openjdk-amd64" "/usr/lib/jvm/java-21-openjdk-amd64" "/usr/lib/jvm/temurin-21-jdk-amd64"; do
        if [[ -d "$jdk_dir" ]]; then
            JAVA_HOME_DETECTED="$jdk_dir"
            break
        fi
    done
fi
if [[ -z "$JAVA_HOME_DETECTED" || ! -d "$JAVA_HOME_DETECTED" ]] && command -v java >/dev/null 2>&1; then
    JAVA_HOME_DETECTED="$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")"
fi
if [[ -z "$JAVA_HOME_DETECTED" || ! -d "$JAVA_HOME_DETECTED" ]]; then
    echo "[prepare-android] ERROR: JDK 17/21 not found; set JAVA_HOME" >&2
    exit 1
fi
export JAVA_HOME="$JAVA_HOME_DETECTED"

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

# Patch Gradle wrapper -> 8.11.1, AGP -> 8.9.1, SDK -> 36/26/36, JDK 17/21 support, pad_overlay.gradle, GodotApp.java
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

# 2. gradle.properties -> disable Gradle daemon to save RAM; toggle ironHorizonPad when --pad is active
gp = os.path.join(staged, "gradle.properties")
gp_txt = ""
if os.path.exists(gp):
    with open(gp, "r", encoding="utf-8") as f:
        gp_txt = f.read()
if "org.gradle.daemon=" not in gp_txt:
    gp_txt = gp_txt.rstrip() + "\norg.gradle.daemon=false\n"
else:
    gp_txt = re.sub(r"(?m)^org\.gradle\.daemon=.*$", "org.gradle.daemon=false", gp_txt)
if enable_pad:
    if "ironHorizonPad=" not in gp_txt:
        gp_txt = gp_txt.rstrip() + "\nironHorizonPad=true\n"
    else:
        gp_txt = re.sub(r"(?m)^ironHorizonPad=.*$", "ironHorizonPad=true", gp_txt)
with open(gp, "w", encoding="utf-8") as f:
    f.write(gp_txt)

# 3. config.gradle -> AGP 8.9.1, compileSdk 36, minSdk 26, targetSdk 36, buildTools 36.0.0, NDK 28.2.13676358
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

# 4. build.gradle -> accept JDK >= 17 (JDK 17 or JDK 21) + apply pad_overlay.gradle cleanly
bg = os.path.join(staged, "build.gradle")
with open(bg, "r", encoding="utf-8") as f:
    txt = f.read()
txt = txt.replace(
    "if (JavaVersion.current() != versions.javaVersion)",
    "if (JavaVersion.current() < versions.javaVersion)",
)
if "apply from: 'pad_overlay.gradle'" not in txt:
    txt = txt.rstrip() + "\n\napply from: 'pad_overlay.gradle'\n"
with open(bg, "w", encoding="utf-8") as f:
    f.write(txt)

# 5. settings.gradle -> include PAD modules when enabled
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

# 6. AndroidManifest.xml -> guarantee appCategory="game" & screenOrientation="sensorLandscape"
am = os.path.join(staged, "AndroidManifest.xml")
with open(am, "r", encoding="utf-8") as f:
    txt = f.read()
txt = txt.replace('android:screenOrientation="landscape"', 'android:screenOrientation="sensorLandscape"')
if 'android:appCategory="game"' not in txt:
    txt = txt.replace('<application', '<application android:appCategory="game"', 1)
with open(am, "w", encoding="utf-8") as f:
    f.write(txt)

# 7. GodotApp.java -> auto-enable GLES3 compatibility fallback ONLY on SwiftShader Vulkan (pastel/swiftshader)
ga = os.path.join(staged, "src", "com", "godot", "game", "GodotApp.java")
with open(ga, "r", encoding="utf-8") as f:
    ga_txt = f.read()
if "getCommandLine()" not in ga_txt:
    idx = ga_txt.rfind("}")
    if idx == -1:
        raise RuntimeError(f"Unexpected GodotApp.java structure at {ga}")
    override_method = """
	@Override
	public java.util.List<String> getCommandLine() {
		java.util.List<String> superArgs = super.getCommandLine();
		java.util.List<String> args = (superArgs != null)
				? new java.util.ArrayList<>(superArgs)
				: new java.util.ArrayList<>();
		if (args.contains("--rendering-driver") || args.contains("--rendering-method")) {
			return args;
		}
		String vkHw = "";
		try {
			Process proc = new ProcessBuilder("getprop", "ro.hardware.vulkan").start();
			try (java.io.BufferedReader reader = new java.io.BufferedReader(
					new java.io.InputStreamReader(proc.getInputStream()))) {
				String line = reader.readLine();
				if (line != null) {
					vkHw = line.trim().toLowerCase(java.util.Locale.US);
				}
			}
			proc.waitFor();
		} catch (Exception ignored) {
		}
		if ("pastel".equals(vkHw) || "swiftshader".equals(vkHw)) {
			Log.i("IronHorizon", "SwiftShader Vulkan detected; auto-enabling GLES3 compatibility fallback");
			args.add("--rendering-driver");
			args.add("opengl3");
			args.add("--rendering-method");
			args.add("gl_compatibility");
		}
		return args;
	}
"""
    ga_txt = ga_txt[:idx] + override_method + ga_txt[idx:]
    with open(ga, "w", encoding="utf-8") as f:
        f.write(ga_txt)
PYEOF

# Ensure local ephemeral debug keystore exists under $HOME/.android (NEVER committed to git!)
mkdir -p "$HOME/.android"
KEYSTORE_PATH="$HOME/.android/iron_horizon_debug.keystore"
if [[ ! -f "$KEYSTORE_PATH" ]]; then
    keytool -genkey -v -keystore "$KEYSTORE_PATH" \
        -storepass android -alias androiddebugkey -keypass android \
        -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=Android Debug,O=IronHorizon,C=US" >/dev/null 2>&1
fi

# Non-destructively update BOTH editor_settings-4.4.tres and editor_settings-4.tres
EDITOR_CFG_DIR="$HOME/.config/godot"
mkdir -p "$EDITOR_CFG_DIR"
python3 - "$EDITOR_CFG_DIR" "$SDK_ROOT" "$JAVA_HOME_DETECTED" "$KEYSTORE_PATH" <<'PYEOF'
import os, re, sys

cfg_dir, sdk_root, java_home, keystore = sys.argv[1:5]
updates = {
    "export/android/android_sdk_path": f'"{sdk_root}"',
    "export/android/java_sdk_path": f'"{java_home}"',
    "export/android/debug_keystore": f'"{keystore}"',
    "export/android/debug_keystore_user": '"androiddebugkey"',
    "export/android/debug_keystore_pass": '"android"',
}

for fname in ("editor_settings-4.4.tres", "editor_settings-4.tres"):
    path = os.path.join(cfg_dir, fname)
    if os.path.exists(path):
        with open(path, "r", encoding="utf-8") as f:
            lines = f.read().splitlines()
    else:
        lines = ['[gd_resource type="EditorSettings" format=3]', "", "[resource]"]

    seen = set()
    out_lines = []
    in_resource = False
    for line in lines:
        stripped = line.strip()
        if stripped == "[resource]":
            in_resource = True
            out_lines.append(line)
            continue
        if stripped.startswith("[") and stripped.endswith("]") and stripped != "[resource]":
            in_resource = False
        matched = False
        if in_resource:
            for k, v in updates.items():
                if re.match(rf"^{re.escape(k)}\s*=", stripped):
                    out_lines.append(f"{k} = {v}")
                    seen.add(k)
                    matched = True
                    break
        if not matched:
            out_lines.append(line)

    if not any(l.strip() == "[resource]" for l in out_lines):
        if out_lines and out_lines[-1] != "":
            out_lines.append("")
        out_lines.append("[resource]")
    for k, v in updates.items():
        if k not in seen:
            out_lines.append(f"{k} = {v}")

    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out_lines) + "\n")
PYEOF

chmod +x "$STAGED/gradlew"
printf '4.4.1.stable\n' > "godot_client/android/build_staged/.build_version"
printf '4.4.1.stable\n' > "$STAGED/.build_version"
touch "$STAGED/.gdignore"
echo "[prepare-android] Staged Godot 4.4.1 Gradle build (AGP 8.9.1 / SDK 36 / JAVA_HOME=$JAVA_HOME / PAD=$ENABLE_PAD) at $STAGED"
