# MILESTONE 04 (`P0`) — Android `targetSdk 36` (`16KB` ELF), Kotlin Plugin & Play Asset Delivery (`PAD`)

> **Read First**: Read `docs/SPEC.md` (Sections 0, 1, 2, 3, 9) and inspect `sim_bridge_gdext/`, `godot_client/`, and `.github/workflows/ci.yml` before editing.

## 1. Role & Goal
Establish the full Android `arm64-v8a` release pipeline (`targetSdk 36`, `minSdk 26`, `appCategory="game"`, `16KB` ELF page alignment via `NDK r28b+`), implement the official Godot v2 Kotlin Android Plugin (`android_plugin_kotlin/`) with Thermal API & Play Integrity (with clean Desktop/quick-export fallback), configure **Google Play Asset Delivery (`PAD`)** (`Base <= 160 MB`, `install-time` packs `<= 900 MB`, total `<= 1.4 GB`), and wire automated Android verification in `.github/workflows/ci.yml` + local preflight fallback so Desktop-only developer machines never deadlock.

## 2. Exact Scope & Files to Create/Update
- `android_plugin_kotlin/`:
  - Complete Gradle project targeting `compileSdk 36`, `minSdk 26`, `targetSdk 36`, Kotlin + official Godot `4.4.1` Android plugin library dependency, building `.aar` + `.gdap` plugin descriptor.
  - `IronHorizonAndroidPlugin.kt` — Exposes singleton `IronHorizonAndroidPlugin`:
    - `getCurrentThermalStatus(): Int` — Safely guarded by `if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)` querying `PowerManager.currentThermalStatus`, returning `-1` on API 26–28.
    - `requestPlayIntegrityToken(nonce: String)` — Invokes Google Play Integrity `StandardIntegrityManager` / `IntegrityManager` asynchronously and emits Godot signals `integrity_token_ready(token)` / `integrity_token_failed(code, msg)`.
    - `getDeviceTierHints(): Dictionary` — Reports total RAM MB, CPU core count, Vulkan API version, and DisplayCutout / SafeArea insets.
- `godot_client/android/build/` (Gradle Export Template Override & PAD Config):
  - `AndroidManifest.xml` fragment enforcing `<application android:appCategory="game">`, `sensorLandscape` (honored on `>=600dp` large screens via `appCategory="game"`), `Immersive Sticky`, edge-to-edge safe margins, and minimum permissions (`INTERNET`, `ACCESS_NETWORK_STATE`, `CHANGE_WIFI_MULTICAST_STATE` for LAN).
  - Play Asset Delivery Gradle modules (`pad_pbr_pack/` `install-time`, `pad_audio_pack/` `install-time`, `pad_expansion_v11/` `on-demand` stub config) wired into `settings.gradle` & `build.gradle`.
- `godot_client/scripts/platform_services.gd` — Checks `Engine.has_singleton("IronHorizonAndroidPlugin")`:
  - On Android with `.aar`: uses native `getCurrentThermalStatus()` (`5s` step-down / `15s` step-up hysteresis) + `requestPlayIntegrityToken()`.
  - On Desktop / non-Gradle export: falls back seamlessly to `p95 Frame-Time` thermal governor + dev-only mock nonce (rejected by production servers).
- `cmake/toolchains/android_arm64_16kb.cmake` — Clean CMake toolchain for `NDK r28b+`, `arm64-v8a`, `ANDROID_PLATFORM=android-26`, strictly passing `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` to `sim_bridge_gdext.so`.
- `scripts/build_android_pad.sh` & `scripts/verify_android_artifacts.sh` — Builds Kotlin `.aar`, cross-compiles `libiron_horizon_gdext.android.template_release.arm64.so`, verifies `llvm-readelf -l` (`LOAD` segments aligned `>= 0x4000`), validates `targetSdkVersion == 36` and `appCategory="game"` via `aapt2`/`apkanalyzer`, and validates `PAD` base `.aab` `<= 160 MB` & total `<= 1,400 MB` via `bundletool`.
- `.github/workflows/ci.yml` — Add `android-arm64-16kb` CI job installing `NDK r28b+`, `JDK 17`, `Godot 4.4.1`, building Kotlin `.aar` + `sim_bridge_gdext` `arm64-v8a` + running `scripts/verify_android_artifacts.sh` + `arm64` `core_sim_tests` bit-identity hash comparison against `x86_64`!

## 3. Strict Engineering Constraints
- **Local Machine Gracefulness**: If `ANDROID_NDK_HOME` or `JAVA_HOME`/`gradle` is not installed on the local machine, `scripts/build_android_pad.sh` must emit a clear diagnostic from `preflight_env.sh` while ALL Desktop builds, Kotlin/Gradle syntax checks, `platform_services.gd` fallback tests, and CI YAML validation still succeed cleanly locally.
- Do NOT recompile Godot engine from source (stock `Godot 4.4.1-stable` release template fits well under `160 MB` Base `.aab` cap!).
- Zero hardcoded Play Store signing keystores or API secrets in git.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. Desktop `cmake --build` + `ctest` + Godot `M03` smoke test (now testing `platform_services.gd` fallback + `p95` hysteresis state transitions) pass `100%`.
2. If local `ANDROID_NDK_HOME` (`r28b+`) is present:
   - Cross-compile `sim_bridge_gdext` for `arm64-v8a` and run `llvm-readelf -l` confirming every `PT_LOAD` segment has `Align >= 0x4000` (`16KB`).
3. If local `gradle`/`JDK 17` is present:
   - `./gradlew :android_plugin_kotlin:assembleRelease` succeeds and outputs `.aar`.
4. Verify `scripts/verify_android_artifacts.sh` and `.github/workflows/ci.yml` syntax cleanly (e.g., `bash -n`, `python3 -c "import yaml; ..."`).

**Report exact verification results (noting which Android checks ran locally vs gated for GitHub Actions CI), then STOP and wait for Milestone 05.**
