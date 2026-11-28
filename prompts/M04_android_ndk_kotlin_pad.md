# MILESTONE 04 (`P0`) — Android `targetSdk 36` (`16KB` ELF), Kotlin Plugin, `PAD <= 940 MB` & Real-Device Sanity Gate

> **Wave 1 — Milestone `M04` (+ Mandatory 15-Minute Real-Phone Gate)**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.2` Sections 0, 1, 2, 3, 9) and inspect `sim_bridge_gdext/`, `godot_client/`, and `.github/workflows/ci.yml` before editing.

## 1. Role & Goal
Establish the full Android `arm64-v8a` phone & emulator pipeline (`targetSdk 36`, `minSdk 26`, `appCategory="game"`, `16KB` ELF page alignment via `NDK r28b+`, **`Vulkan Mobile` primary + automatic `GLES3` fallback**), implement the official Godot v2 Kotlin Android Plugin (`android_plugin_kotlin/`) with Thermal API & Play Integrity (with clean Desktop/quick-export fallback), ship **BOTH** (a) **direct `.apk` export + `adb install`** for rapid real-phone / emulator testing (supporting `arm64-v8a` + optional `x86_64` debug ABI for `x86_64` emulators) AND (b) **Google Play Asset Delivery (`PAD` `.aab`)** (`Base <= 160 MB`, `install-time` packs `<= 500 MB`, total **`<= 940 MB`**), wire automated verification in `.github/workflows/ci.yml`, and execute the mandatory **15-Minute Real-Device Android Sanity Gate** before expanding into Wave 2 & Wave 3.

## 2. Exact Scope & Files to Create/Update
- `android_plugin_kotlin/`:
  - Complete Gradle project (`Gradle 8.10+` wrapper running cleanly on **JDK 17 or JDK 21** targeting JVM 17 bytecode) targeting `compileSdk 36`, `minSdk 26`, `targetSdk 36`, Kotlin + official Godot `4.4.1` Android plugin library dependency, building `.aar` + `.gdap` plugin descriptor.
  - `IronHorizonAndroidPlugin.kt` — Exposes singleton `IronHorizonAndroidPlugin`:
    - `getCurrentThermalStatus(): Int` — Safely guarded by `if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)` querying `PowerManager.currentThermalStatus`, returning `-1` on API 26–28.
    - `requestPlayIntegrityToken(nonce: String)` — Invokes Google Play Integrity `StandardIntegrityManager` / `IntegrityManager` asynchronously and emits Godot signals `integrity_token_ready(token)` / `integrity_token_failed(code, msg)`.
    - `getDeviceTierHints(): Dictionary` — Reports total RAM MB, CPU core count, Vulkan API version (or `0` when GLES3 fallback is active), and DisplayCutout / SafeArea insets.
- `godot_client/android/build/` & `godot_client/export_presets.cfg` (Gradle Export Template Override, Direct `.apk` Preset & PAD Config):
  - `AndroidManifest.xml` fragment enforcing `<application android:appCategory="game">`, `sensorLandscape` (honored on `>=600dp` large screens via `appCategory="game"`), `Immersive Sticky`, edge-to-edge safe margins, and minimum permissions (`INTERNET`, `ACCESS_NETWORK_STATE`, `CHANGE_WIFI_MULTICAST_STATE` for LAN).
  - Dual export presets in `export_presets.cfg`:
    1. **`Android APK (Phone & Emulator)`** — Direct `.apk` (`arm64-v8a`, optional `x86_64` debug flag) ready for immediate `adb install -r` testing on phones and `emulator-5554`.
    2. **`Android AAB (Play Store PAD)`** — `arm64-v8a` release `.aab` with Play Asset Delivery Gradle modules (**`pad_pixel_pack/`** `install-time <= 220 MB`, `pad_audio_pack/` `install-time <= 260 MB`, combined `install-time <= 500 MB`, `pad_expansion_v11/` `on-demand <= 300 MB` stub config) wired into `settings.gradle` & `build.gradle`.
- `godot_client/scripts/platform_services.gd` — Checks `Engine.has_singleton("IronHorizonAndroidPlugin")`:
  - On Android with `.aar`: uses native `getCurrentThermalStatus()` (`5s` step-down / `15s` step-up hysteresis) + `requestPlayIntegrityToken()` + detects active renderer (`Vulkan Mobile` vs `GLES3` fallback).
  - On Desktop / non-Gradle export: falls back seamlessly to `p95 Frame-Time` thermal governor + dev-only mock nonce (rejected by production servers).
- `cmake/toolchains/android_arm64_16kb.cmake` & `cmake/toolchains/android_x86_64_16kb.cmake` — Clean CMake toolchains for `NDK r28b+`, `ANDROID_PLATFORM=android-26`, strictly passing `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` to `sim_bridge_gdext.so`.
- `scripts/build_android_apk.sh`, `scripts/build_android_pad.sh` & `scripts/verify_android_artifacts.sh` — Builds Kotlin `.aar`, cross-compiles `libsim_bridge_gdext.android.template_{debug,release}.arm64.so` (and optional `x86_64` for local emulator), exports direct `.apk` + installs/launches via `adb` when a device/emulator is connected, verifies `llvm-readelf -l` (`LOAD` segments aligned `>= 0x4000`), validates `targetSdkVersion == 36` and `appCategory="game"` via `aapt2`/`apkanalyzer`, and validates `PAD` base `.aab` `<= 160 MB`, `install-time` packs `<= 500 MB`, & total **`<= 940 MB`** via `bundletool`.
- `.github/workflows/ci.yml` — Add `android-arm64-16kb` CI job installing `NDK r28b+`, `JDK 17/21`, `Godot 4.4.1`, building Kotlin `.aar` + `sim_bridge_gdext` `arm64-v8a` + direct `.apk` + `.aab` + running `scripts/verify_android_artifacts.sh` + `arm64` `core_sim_tests` bit-identity hash comparison against `x86_64`!

## 3. Strict Engineering Constraints
- **Local Machine Gracefulness**: If `ANDROID_NDK_HOME` or `JAVA_HOME`/templates are absent on a dev machine, `scripts/build_android_*.sh` emits a clear diagnostic from `preflight_env.sh` while ALL Desktop builds, `platform_services.gd` fallback tests, and CI YAML validation still succeed cleanly locally.
- Do NOT recompile Godot engine from source (stock `Godot 4.4.1-stable` release template fits well under `160 MB` Base `.aab` cap!).
- **ZERO Fake Jetpack Compose / Standalone `app/` Substitute Projects**: Never create a Kotlin/Compose `MainActivity` or `2D Canvas` mock APK! Export MUST run exclusively via `godot --headless --path godot_client --export-debug / --export-release` with `window/handheld/orientation=4` (`sensor_landscape`) and `screen/immersive_mode=true`.
- Zero hardcoded Play Store signing keystores or API secrets in git.

## 4. Mandatory Acceptance Gates (Automated #1–#4 + Human-in-the-Loop #5)
1. **Gate #1 — Desktop Build, Zero-FP & Dual-Renderer Smoke**: Desktop `cmake --build` + `ctest` + 3-part Zero-FP gate + Godot `M03` smoke test (verifying BOTH `--rendering-method mobile` and `--rendering-driver opengl3` `GLES3` fallback, `0` shader/script errors, non-vacuous submission count `<= 140` DC, and `platform_services.gd` hysteresis) pass `100%`.
2. **Gate #2 — `NDK r28b+` `16KB` ELF & Kotlin `.aar` (`Gradle 8.10+`)**: When `ANDROID_NDK_HOME` (`r28b+`) is present, cross-compile `sim_bridge_gdext` for `arm64-v8a`, run `llvm-readelf -l` confirming every `PT_LOAD` segment has `Align >= 0x4000` (`16KB`), and run `./gradlew :android_plugin_kotlin:assembleRelease` cleanly on JDK 17/21.
3. **Gate #3 — Native Godot `.apk`, Landscape/Immersive Manifest Audit & `adb` Boot**: Export direct `.apk` (`scripts/build_android_apk.sh`), and in `scripts/verify_android_artifacts.sh`:
   - Verify via `unzip -l` that BOTH `lib/arm64-v8a/libgodot_android.so` AND `lib/arm64-v8a/libsim_bridge_gdext.android.template_*.arm64.so` exist inside the `.apk` (blocking any fake non-Godot Compose wrapper!).
   - Verify via `aapt2 dump xmltree` / `apkanalyzer manifest print` that `targetSdkVersion == 36`, `android:appCategory="game"`, `android:screenOrientation="sensorLandscape"`, and `immersive_mode=true` (blocking portrait orientation and visible status/gesture bars!).
   - If `adb devices` shows a connected phone or emulator (e.g., `emulator-5554`), install via `adb install -r`, launch `com.ironhorizon.tacticalcommand`, and verify `0` native crashes / fatal exceptions in `adb logcat` for `15s`.
4. **Gate #4 — `PAD <= 940 MB` & CI Workflow Integrity**: Verify `scripts/verify_android_artifacts.sh` enforces `Base <= 160 MB`, `install-time <= 500 MB` (`pad_pixel_pack/ <= 220 MB` + `pad_audio_pack/ <= 260 MB`), and `Total PAD <= 940 MB` via `bundletool` (when available), and validate all shell scripts & `.github/workflows/ci.yml` (`android-arm64-16kb` + `x86_64 == arm64` hash parity) syntax cleanly (`bash -n`, YAML lint).
5. **Gate #5 — Real-Device Android Sanity Gate (Human-in-the-Loop — 15 Minutes)**:
   - Install the exported `.apk` (or `bundletool` universal `.apks`) onto a **physical Android phone** (`arm64-v8a`, Adreno or Mali GPU, `3–4 GB+` RAM) and play a continuous **15-minute `ATC vs VID` match**:
     - Confirm locked **`60 FPS`** (or smooth `45 FPS` on ultra-budget `GLES3` hardware), **`<= 140` Draw Calls**, and **`< 256 MB` VRAM** via live GPU profiling.
     - Confirm crisp `2.5D` orthographic pixel visuals (**`0` mixels**, clean hardware `Z-Buffer` depth over elevations/bridges/water/air, readable `Normal Map` dynamic lighting).
     - Confirm `TouchInputFSM` ergonomics feel responsive on real glass (`0` Radial-vs-DrawFormation misfires, `48dp` targets, `>= 72%` open viewport, legible `AR RTL` & `EN LTR` HUD).
     - Confirm `0` native crashes, ANRs, or thermal throttling runaway (`IronHorizonAndroidPlugin.getCurrentThermalStatus()` hysteresis verified).
   - Record findings and fix any real-device UX/perf friction before leaving Wave 1.

**Report exact verification results (noting automated local/CI checks AND Gate #5 real-phone findings), commit `M04` cleanly, then STOP and wait for Milestone 06 (`prompts/M06_adaptive_ai_official_maps.md` — closing Wave 1 before Wave 2/3).**
