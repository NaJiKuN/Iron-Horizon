# MILESTONE 03 (`P0`) — Godot `4.4.1-stable` `Vulkan Mobile` `GDExtension` & Playable Desktop Vertical Slice

> **Read First**: Read `docs/SPEC.md` (Sections 1, 3, 6, 8) and inspect `core_sim/` from `M01`–`M02` before editing.

## 1. Role & Goal
Build the native C++20 `GDExtension` (`sim_bridge_gdext/` linked to pinned `godot-cpp` tag `godot-4.4.1-stable`) and the `Godot 4.4.1-stable` **`Vulkan Mobile`** client (`godot_client/`), achieving a **complete, playable Desktop vertical slice** (`ATC vs VID` mini-ruleset via `LocalLoopback`) with zero-alloc `ExtractRenderState` interpolation, pre-allocated per-bucket `MultiMesh` rendering, double-buffered `60 FPS` `Fog of War` shaders, `TilePacked4B` heightfield/cliff/water/bridge/flood terrain generation, tactical ground overlays, `GreyboxAssetFactory` + `AssetManifest`, `45°–82°` Camera, **Collision-Free Touch/Mouse FSM**, and collapsible `RTL/LTR` Mobile HUD (`>=72%` open viewport).

## 2. Exact Scope & Files to Create
- `sim_bridge_gdext/`:
  - `CMakeLists.txt` integration for `godot-cpp` (`godot-4.4.1-stable`, Desktop `x86_64` build target + Android `arm64-v8a` target ready for `M04`).
  - `src/register_types.cpp` & `src/sim_bridge_node.hpp/.cpp` — Exposes `IronHorizonSimBridge` (`Node`) to Godot. Owns `prev_frame` & `curr_frame` pre-allocated `RenderFrameBuffer`s, steps `core_sim` at `20 Hz` (`MaxCatchUpTicksPerFrame = 3`), calls `ExtractRenderState(local_slot, curr_frame)` with `0` heap allocs, interpolates transforms/rotations at render FPS (`60/45/30`), performs `16×16` chunk frustum culling, expands `1..5` infantry squads (`Bounded Loose Wedge <=1.1t`) & `1..4` FPV swarms, packs fixed-capacity per-bucket `MultiMesh` float buffers via `RenderingServer::multimesh_set_buffer` (`visible = count > 0`), uploads `256×256` `R8` `fow_prev`/`fow_curr` textures at `4–5 Hz`, and exposes fast 3D spatial ray picking (including dual 3D + ground-reticle aircraft picking).
  - `src/asset_manifest_loader.hpp/.cpp` & `src/greybox_asset_factory.hpp/.cpp` — Reads `data/asset_manifest.json`; loads `.glb` PBR assets when present, or generates **silhouette-distinct military stand-in meshes** (beveled tank hull + separate turret/barrel, swept-wing jet, rotor gunship, squad soldier VAT stand-in, factory/HQ/turret structures with `Vertex PartMask` & `RGBA16F` mini-VAT texture) so gameplay looks crisp and legible Day-1.
  - `src/terrain_chunk_builder.hpp/.cpp` — Builds deterministic `16×16` 3D chunk meshes directly from `TilePacked4B` (`Elevation Tiers 0..3` at `3.0m`, cliff skirts, biome splat weights, bridge deck/abutment swap, and dynamic rising flood-water plane).
- `godot_client/`:
  - `project.godot` — Pinned to `Godot 4.4.1-stable`, **`rendering_method="mobile"` (Vulkan Mobile)**, `godot_client/bin/iron_horizon.gdextension`.
  - `shaders/`:
    - `unit_pbr_partmask.gdshader` — Full PBR (`Albedo + Normal + ORM`), `INSTANCE_COLOR` team tint + hit-flash/damage, `INSTANCE_CUSTOM` GPU spin (halts on blackout/EMP/EMCON/FrozenGhost), barrel recoil, launcher pitch, **`-15° Barrel Droop` strictly on `Total Blackout`/`EMP`** (partial `Low Power` dims emissive `50%` without droop), `Shader Y-Clip` for scaffold/MCR, stealth alpha, and FoW sampling.
    - `infantry_vat_pbr.gdshader` — `RGBA16F` VAT `texelFetch` + frame lerp (`LOD1` skips normal fetch), `4` clips (`Idle, Sprint, Fire, KneelProne`).
    - `terrain_fow_splat.gdshader` & `water_flood_fow.gdshader` — `4`-biome PBR splatmap + **double-buffered `60 FPS` temporally interpolated `Fog of War` (`mix(fow_prev, fow_curr, fow_lerp)`)** with smooth bilinear edges.
    - `tactical_ground_overlay.gdshader` — Projected build-footprint grid (`green/red` over uneven elevation), build-radius perimeter (`12t`/`5t`), weapon range ring, selection rings, health/veterancy bars, waypoints, rally lines, and `DrawFormation` slot markers (**zero `ImmediateMesh`**).
  - `scripts/` (Thin `GDScript` — `0` per-unit loops!):
    - `camera_controller.gd` — `45°–82°` zoom-coupled pitch, `Dominant-Intent` 2-finger pinch/yaw lock (`>18°`), `48dp` auto-compass, Strategic Zoom NATO icon transition.
    - `touch_input_fsm.gd` — **Exact Collision-Free Touch/Mouse FSM**: `Tap <250ms` (context-smart + `Double-Tap` type select), `Drag >10dp` (Inertial Pan or `0ms` Lasso when `Lasso` pill active), `Long-Press >=260ms` (Lasso if no selection; **6-Slice Radial Wheel** with selection committing on release at **any drag `>24dp` — NEVER morphing into `DrawFormation`**!), and **isolated `DrawFormation`** via left-thumb `Form` hold-pill + swipe OR 2-finger selected parallel drag. Full mouse+keyboard desktop parity for rapid testing.
    - `hud_controller.gd` & `scenes/main_match.tscn` — Collapsible bottom-right Context Drawer (`>=72%` open viewport), North-Up Minimap + Frustum + 2-tier Power visual feedback (`Low Power` hides Radar blips with amber/red border while keeping Visual map interactive), `4` Battalion badges, Sub-Type filter, `X` Deselect, `48dp` touch targets, `AR RTL` / `EN LTR` decoupled from `HUD Handedness`, and `p95` Frame-Time Governor.
- `data/asset_manifest.json` — Complete asset manifest schema mapping every archetype ID to PAD `.glb`/audio paths with `greybox_profile` fallback metadata.

## 3. Strict Engineering Constraints
- **`0` per-unit `Node3D`s**, **`0` `PhysicsServer3D` bodies**, **`0` `ImmediateMesh`**, **`0` per-unit `GDScript` loops**.
- Zero mid-match `multimesh_allocate_data` calls (all per-bucket capacities pre-allocated on match load).
- Verify `AssetManifest` hot-swap by testing load of at least 1 real `.glb` alongside `GreyboxAssetFactory` stand-ins.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. Desktop C++ build (`core_sim` + `sim_bridge_gdext` shared library) succeeds cleanly with `0` warnings.
2. `godot --headless --path godot_client --quit` loads `IronHorizonSimBridge` GDExtension cleanly with `0` script/shader compilation errors.
3. Automated Godot scene smoke test (`godot_client/tests/run_smoke_test.gd` runnable via `godot --headless --path godot_client -s tests/run_smoke_test.gd`):
   - Boots `ATC vs VID` vertical slice, executes `PlaceScaffold`, `EnqueueUnit`, `SetRallyPoint`, `Move`, `AttackMove`, `DrawFormation`, `AttackGround`, and `DeployOrPackMcr` via `IronHorizonSimBridge`.
   - Verifies `0` Godot errors, `visible_draw_calls <= 220`, `FoW` texture updates smoothly, `TouchFSM` unit test asserts Radial Wheel release at `120dp` drag commits Radial action and NEVER triggers `DrawFormation`, and `HUD` viewport coverage `<= 28%` (`>= 72%` open).
4. All prior `M01`–`M02` `ctest` suites still pass `100%`.

**Report exact build, shader, draw-call, and smoke-test metrics, then STOP and wait for Milestone 04.**
