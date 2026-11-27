# AGENTS.md — IRON HORIZON: TACTICAL COMMAND (`v4.1` Engineering Constitution)

> **Normative Source of Truth**: Read [docs/SPEC.md](docs/SPEC.md) (`v4.1`) completely before creating or modifying code. Every rule below is **non-negotiable** across all `3` Waves and `18` Sub-Sessions.

---

## 1. Strict Layer Isolation
- **`core_sim/`**: Pure C++20 static library. **ZERO Godot headers, ZERO OS/filesystem/network I/O, ZERO global mutable state.**
  - Only permitted third-party dependencies: audited vendored **`third_party/lz4/`** and **`third_party/xxhash/`**, isolated into a separate CMake static library **`core_sim_third_party`**.
- **`sim_bridge_gdext/`**: Official pinned `godot-cpp` (`godot-4.4.1-stable`) GDExtension. Never holds raw pointers into `core_sim` ECS internals; communicates strictly through `ISimulationWorld` and pre-allocated double-buffered `RenderFrameBuffer` (`v4.1`).
- **`godot_client/`**: Thin `GDScript` UI, Menus, Lobby HTTP/WS glue, Android Plugin singleton calls, Camera/Touch FSM. **`0` per-unit `GDScript` loops.**

## 2. 3-Part Zero-FP Determinism Gate (`core_sim/`)
`clang-tidy` alone does NOT ban floating-point types. Determinism inside `core_sim/(include|src)/` is enforced by ALL THREE gates simultaneously:
1. **`tools/check_determinism_ast.py`**: Fails CI on any `float`, `double`, `long double`, `<cmath>`, `std::unordered_map`, `std::unordered_set`, `std::rand`, `std::chrono`, or pointer-address sorting inside `core_sim/(include|src)/`.
2. **Compiler Hard-Ban + Binary Audit**: Compile target `core_sim` with **`PRIVATE` `-mgeneral-regs-only`** (GCC/Clang `x86_64` & `arm64`, keeping `third_party/{lz4,xxhash}` C units `lz4.c`/`xxhash.c` in `core_sim_third_party` without `-mgeneral-regs-only`, and never leaking `-mgeneral-regs-only` via `PUBLIC` to `godot-cpp` or GoogleTest), and verify `libcore_sim.a` via **`objdump`/`llvm-objdump`** proving **`0` floating-point instructions** (`x86_64` x87/SSE/AVX and `arm64` FP/NEON).
3. **Scoped `clang-tidy -Werror`**: `HeaderFilterRegex: 'core_sim/(include|src)/.*'` (excluding `third_party/`) for bugprone/concurrency/type checks.
- **Pure-Integer JSON Only**: Every JSON file under `data/` (including `balance_matrix.json`, `factions/*.json`, `maps/*.json`, `scenarios/*.json`, and `asset_manifest.json` pixel/bps coordinates) uses pure integers (`_bps`, `_cm`, `_cm_per_sec`, `_ticks`, `_px`), enforced by `tools/validate_ruleset.py` and `core_sim/include/iron_horizon/data/pure_int_json.hpp`.
- **Stateless `LazyFlowField`**: Keyed strictly by `(DestinationTile, PassabilityMask, ClearanceTier, ChunkTerrainVersion)` with zero history or PRNG usage.
- **Tick Ceilings (`600` entities)**: `<= 1.2 ms` local reference benchmark (`x86_64`), `<= 2.5 ms` Mid-Tier Android (`Snapdragon 778G`), **`<= 3.0 ms`** shared Cloud CI safety ceiling, and strictly **`0` heap allocations** during `StepTick`.

## 3. Zero-Alloc Viewer-Filtered Render Bridge (`v4.1`)
- `prev_frame` and `curr_frame` (`RenderFrameBuffer`) are pre-allocated **once at match start** and swapped every `20 Hz` tick.
- `ISimulationWorld::ExtractRenderState(viewer_slot, out)` MUST execute with **`0` heap allocations (`0` calls to `operator new`)** and populate all `8` fixed-capacity spans (`entities[1024]`, `projectiles[384]`, `radar_blips[600]`, `fow_r8_grid[w*h]`, `vfx_events[512]`, `audio_events[128]`, `production_queues[32]`, `tactical_pings[16]`), `hud`, and `scenario_hud` strictly filtered against `viewer_slot`'s `SensorGrid4Hz` & `PerPlayerGhostMap`.
- `RenderEntityPacked::flags` strictly separates `Bit3: LowPowerDim` (`50%` emissive dim, no droop) from `Bit4: TotalBlackoutDroop` (`barrel_droop` / `-15°` powered-down frame).

## 4. `2.5D` Orthographic Isometric Pixel Constraints
- **Engine & Renderers**: `Godot 4.4.1-stable`, `Node3D` locked orthographic isometric camera (`45°` azimuth, `35.264°`/`30°` pitch), **`Vulkan Mobile` primary (`rendering/renderer/rendering_method="mobile"` & `.mobile="mobile"`) + automatic `GLES3` fallback (`rendering/rendering_device/fallback_to_opengl3=true`)**. All shaders MUST compile cleanly under BOTH `--rendering-method mobile` and `--rendering-driver opengl3` (fail CI on any `SHADER ERROR`/`SCRIPT ERROR`/`ERROR:` log line; never rely solely on `--headless` exit code or Dummy-renderer `0` DC/VRAM counters).
- **Pixel-Scale Lock**: Canonical `16 px = 1.0 World Meter`, strict **`Nearest-Neighbor`** filtering (`0` bilinear blur, `0` mixels).
- **Pre-Allocated `MultiMesh` Buckets**: `Infantry = 256`, `VehicleHull = 192`, `VehicleTurret = 192`, `Air/Naval = 96`, `Building = 96`, `Projectiles = 384`. Hardware `Z-Buffer` handles depth occlusion against `TilePacked4B` 3D heightfield terrain, bridges, and flood water.
- **Explicit Bans**:
  - **ZERO per-unit `Node3D` or `PhysicsServer3D` bodies.**
  - **ZERO `RGBA16F VAT`** (infantry use `8`-dir animated sprite sheets: `4` clips × `4–6` frames).
  - **ZERO `ImmediateMesh`** (all tactical overlays use instanced `MultiMesh` or ground projection shaders).
  - **ZERO mid-match `multimesh_allocate_data` calls.**
- **Art Pipeline**: Layer 1 C++ `GreyboxPixelAtlasFactory` (Day-1 procedural `Diffuse + Normal + TeamMask`); Layer 2 `tools/pixel_bake_pipeline/` outputting `Diffuse + Normal + TeamColorMask + Pivot JSON` into `pad_pixel_pack/` via `data/asset_manifest.json` with zero code changes.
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
