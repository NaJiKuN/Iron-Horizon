# AGENTS.md — IRON HORIZON: TACTICAL COMMAND (`v4.2` Engineering Constitution)

> **Normative Source of Truth**: Read [docs/SPEC.md](docs/SPEC.md) (`v4.2`) completely before creating or modifying code. Every rule below is **non-negotiable** across all `3` Waves and `18` Sub-Sessions.

---

## 1. Strict Layer Isolation
- **`core_sim/`**: Pure C++20 static library. **ZERO Godot headers, ZERO OS/filesystem/network I/O, ZERO global mutable state.**
  - Only permitted third-party dependencies: audited vendored **`third_party/lz4/`** and **`third_party/xxhash/`**, isolated into a separate CMake static library **`core_sim_third_party`**.
- **`sim_bridge_gdext/`**: Official pinned `godot-cpp` (`godot-4.4.1-stable`) GDExtension. Never holds raw pointers into `core_sim` ECS internals; communicates strictly through `ISimulationWorld` and pre-allocated double-buffered `RenderFrameBuffer` (`v4.2`).
- **`godot_client/`**: Thin `GDScript` UI, Menus, Lobby HTTP/WS glue, Android Plugin singleton calls, Camera/Touch FSM. **`0` per-unit `GDScript` loops.**

## 2. 3-Part Zero-FP Determinism Gate & Entity-Center Sockets (`core_sim/`)
`clang-tidy` alone does NOT ban floating-point types. Determinism inside `core_sim/(include|src)/` is enforced by ALL THREE gates simultaneously:
1. **`tools/check_determinism_ast.py`**: Fails CI on any `float`, `double`, `long double`, `<cmath>`, `std::unordered_map`, `std::unordered_set`, `std::rand`, `std::chrono`, or pointer-address sorting inside `core_sim/(include|src)/`.
2. **Compiler Hard-Ban + Binary Audit**: Compile target `core_sim` with **`PRIVATE` `-mgeneral-regs-only`** (GCC/Clang `x86_64` & `arm64`, keeping `third_party/{lz4,xxhash}` C units `lz4.c`/`xxhash.c` in `core_sim_third_party` without `-mgeneral-regs-only`, and never leaking `-mgeneral-regs-only` via `PUBLIC` to `godot-cpp` or GoogleTest), and verify `libcore_sim.a` via **`objdump`/`llvm-objdump`** proving **`0` floating-point instructions** (`x86_64` x87/SSE/AVX and `arm64` FP/NEON).
3. **Scoped `clang-tidy -Werror`**: `HeaderFilterRegex: 'core_sim/(include|src)/.*'` (excluding `third_party/`) for bugprone/concurrency/type checks.
- **Pure-Integer JSON & Entity-Center `[0,0,0]` Socket Law**: Every JSON file under `data/` (including `sockets_m02_tables.json` authored in `M02a`, `balance_matrix.json`, `factions/*.json`, `maps/*.json`, `scenarios/*.json`, and `asset_manifest.json`) uses pure integers (`_bps`, `_cm`, `_cm_per_sec`, `_ticks`, `_px`), with **all unit/building sockets measured strictly relative to Entity Center `[0, 0, 0]`** (never corner-origin!). Tool-only configs with hex colors (`tools/pixel_bake_pipeline/bake_manifest.json`) stay outside `data/`.
- **Closed `149/149` Canonical Entity Registry**: `48` faction structures + `87` faction units + `14` neutral/sub-entities (`0` entity slots wasted on static `TilePacked4B.cover_flood` rubble).
- **Stateless `LazyFlowField`**: Keyed strictly by `(DestinationTile, PassabilityMask, ClearanceTier, ChunkTerrainVersion)` with zero history or PRNG usage.
- **Tick Ceilings (`600` entities)**: `<= 1.2 ms` local reference benchmark (`x86_64`), `<= 2.5 ms` Mid-Tier Android (`Snapdragon 778G`), **`<= 3.0 ms`** shared Cloud CI safety ceiling, and strictly **`0` heap allocations** during `StepTick`.

## 3. Zero-Alloc Viewer-Filtered Render Bridge (`v4.2`)
- `prev_frame` and `curr_frame` (`RenderFrameBuffer`) are pre-allocated **once at match start** and swapped every `20 Hz` tick.
- `ISimulationWorld::ExtractRenderState(viewer_slot, out)` MUST execute with **`0` heap allocations (`0` calls to `operator new`)** and populate all `8` fixed-capacity spans (`entities[1024]`, `projectiles[384]`, `radar_blips[600]`, `fow_r8_grid[w*h]`, `vfx_events[512]`, `audio_events[128]`, `production_queues[32]`, `tactical_pings[16]`), `hud`, and `scenario_hud` strictly filtered against `viewer_slot`'s `SensorGrid4Hz` & `PerPlayerGhostMap`.
- `RenderEntityPacked::flags` strictly separates `Bit3: LowPowerDim` (`50%` emissive dim, no droop) from `Bit4: TotalBlackoutDroop` (`barrel_droop` / `-15°` powered-down frame).

## 4. `2.5D` True `2:1` Dimetric Pixel & `10`-Atlas Constraints
- **Engine, `30.00°` Pitch & Renderers**: `Godot 4.4.1-stable`, `Node3D` locked **True `2:1` Dimetric Orthographic Camera (`45.00°` azimuth / `4500 cdeg`, `30.00°` pitch / `3000 cdeg` — never `35.264°`!)**, **`Vulkan Mobile` primary (`rendering/renderer/rendering_method="mobile"` & `.mobile="mobile"`) + automatic `GLES3` fallback (`rendering/rendering_device/fallback_to_opengl3=true`)**. All shaders MUST compile cleanly under BOTH `--rendering-method mobile` and `--rendering-driver opengl3` (fail CI on any `SHADER ERROR`/`SCRIPT ERROR`/`ERROR:` log line).
- **Unclipped Pixel-Scale Lock**: Canonical `16 px = 1.0 World Meter` (`Tile = 48×24 px` base), strict **`Nearest-Neighbor`** filtering (`0` mixels). Unclipped structure frames: `1×1 = 64×64`, `2×2 = 112×112`, `3×3 = 160×144`, `4×4 = 208×192` px.
- **Match-Scoped Per-Atlas `MultiMesh` + `FORMAT_RGBA8` `FrameRect LUT`**: `10` logical Shelf-Packed atlases (`{atc,vid,hfs}_{units,buildings,naval}_atlas` + `map_neutral_props_atlas`). Only active match factions load into VRAM (`1v1` skips the 3rd faction, dry maps skip `*_naval_atlas`). Each loaded atlas pass uses a `1×1` quad `MultiMesh` scaled per-instance via `Transform3D` from a **`2048×2` lossless `FORMAT_RGBA8` 2-texel `FrameRect LUT`** (`16 KB`/atlas — `100%` `Vulkan` + `GLES3` compatible; never `Image::FORMAT_RGBA16UI`, which does not exist in Godot `4.4.1`).
- **Dual `res://` Import + Lossless Mask**: `Diffuse` & `Normal` import via Godot `res://` (`ASTC 4×4` + `ETC2` fallback — never ASTC-only `.ktx2` paths); `Mask` (`R=TeamColor, G=Emissive, B=Metallic, A=ContactAO`) stays **lossless `RGBA8`** to prevent `4×4` block bleed.
- **Explicit Bans**:
  - **ZERO per-unit `Node3D` or `PhysicsServer3D` bodies.**
  - **ZERO `RGBA16F VAT`** (infantry use `8`-dir animated sprite sheets: `4` clips × `4` frames = `128` frames).
  - **ZERO `ImmediateMesh`** (all tactical overlays use instanced `MultiMesh` or ground projection shaders).
  - **ZERO mid-match `multimesh_allocate_data` calls.**
  - **ZERO Standalone Android `app/` / Jetpack Compose / WebView / `2D Canvas` Substitute Apps**: Every Android `.apk`/`.aab` MUST be exported natively from `godot_client/` by `Godot 4.4.1-stable` packaging `libgodot_android.so` + `libsim_bridge_gdext.android.*.so`, enforcing `window/handheld/orientation=4` (`sensor_landscape`), `screen/immersive_mode=true`, `<application android:appCategory="game">`, and `<activity android:screenOrientation="sensorLandscape">`. Never fabricate a Kotlin/Compose `Canvas` mock UI to stand in for Godot.
- **Art Pipeline & Reversed Dependency**: `M02a` writes `data/sockets_m02_tables.json` from `SPEC.md` §4.6; `M03b` ships C++ `GreyboxPixelAtlasFactory`; `M09a` authors `tools/pixel_bake_pipeline/bake_manifest.json`, validates socket parity against `M02a`, and outputs `10` Shelf-Packed atlas bundles + `data/asset_manifest.json` with zero C++ changes.
- **Render & Storage Caps**:
  - Mid Tier (`3–4 GB RAM`, Vulkan/GLES3): `60 FPS`, **`<= 140` Draw Calls**, **`< 256 MB` VRAM**.
  - High Tier (`8 GB+ RAM`): `60 FPS`, **`<= 180` Draw Calls**, **`< 384 MB` VRAM**.
  - Android Packaging: Direct `.apk` (`arm64-v8a`, optional `x86_64` debug ABI) + Play Store `PAD` `.aab` (**`Base <= 160 MB`**, **`install-time <= 500 MB`**, **`Total PAD <= 940 MB`**, `targetSdk 36`, `16KB` ELF alignment).

## 5. SAGE Composable Traits & Gameplay Integrity
- **Zero Hardcoded Faction Switches**: Never switch on faction IDs in `core_sim/`, AI, or HUD. All mechanics (`BeamCascade`, `ChainJump`, `SelfDetonate`, `CloakRule`, `TunnelNetwork`, `Fireport`, `Salvage`, etc.) live in data-driven `TraitRegistry`.
- **Collision-Free Touch FSM**: Long-Press Radial Wheel commits on release at any drag `> 24dp` and NEVER morphs into `DrawFormation`. `HUD` keeps `>= 72%` open viewport (`48dp` targets, `AR RTL` / `EN LTR` decoupled from Handedness).
- **Protected Audio**: `<= 24ch` (`4` TAC-COM, `2` Barks, `18` Combat SFX) with strict `FoW Audio Gate`, `Persistent Tactical Zones` immune to thermal culling.

## 6. Hardened Lockstep & Backend Security
- **Zero `cgo`** in `relay_server_go/`. Run `verifier_cpp` strictly inside a bounded **`RLIMIT_CPU`/`RLIMIT_AS` Subprocess Pool** with early stop at the first diverging `HashCheckpoint` and `NO_CONTEST` on dual divergence.
- **Compile-Time Fail-Closed**: `DevMockAttestationGate` MUST be guarded by `//go:build dev_mock_attestation`. Default `go build` compiles ONLY `PlayIntegrityAttestationGate`.
- **Server-Only ELO**: `authenticated` users have read-only RLS access to ELO/Ranked tables; writes are strictly `service_role` only. Zero hidden bots in Ranked (`60s` cold queue explicitly offers Unranked vs Adaptive AI).

## 7. Execution & Sub-Session Commit Discipline
- Execute strictly in **3-Wave / 18-Sub-Session-Row** order (see [README.md](README.md); Row 18 splits into `M10a` + `M10b` for `19` clean commits):
  - **Wave 1 (Rows 1–10)**: `M01a` → `M01b` → `M02a` → `M02b` → `M02c` → `M03a` → `M03b` → `M03c` → `M04` [+ 15m Real-Phone Gate] → `M06`
  - **Wave 2 (Rows 11–16)**: `M07a` → `M07b` → `M08` → `M09a` → `M09b` → `M09c`
  - **Wave 3 (Rows 17–18)**: `M05` → `M10a / M10b` (2 focused commits)
- **One Sub-Session = One Clean `git commit`**: Never advance to the next sub-session until every automated test in the current sub-session's Acceptance Gate passes with `0` warnings and `0` `TODO`/`FIXME`/`STUB` markers.
- **Never weaken, skip, or delete an existing test to pass.** Fix the implementation.
