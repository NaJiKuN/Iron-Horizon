# MILESTONE 08 (`P1`) — Deterministic `ScenarioRunner` & `7` Complete Playable Scenarios

> **Wave 2 — Milestone `M08`**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.2` Sections 1, 6, 8) and inspect `crates/core_sim/src/world/` and `godot_client/scripts/hud_controller.gd` before editing.

## 1. Role & Goal
Implement the pure-integer deterministic **`ScenarioRunner`** inside `crates/core_sim/src/scenario/` (fully serialized in `Lz4Snapshot` for save/load & replay parity), wire HUD objectives, tutorial callouts, and `TAC-COM` cue events directly into `v4.2` **`RenderFrameBuffer::scenario_hud`** (`ScenarioHudState` + `[ScenarioObjectiveView; 8]` + `highlight_control_hash`, zero heap allocations), and author all **`7` complete, playable, verified single-player scenarios** (`1` Interactive Tutorial + `3` Faction Campaign Operations + `3` Sub-Commander Tactical Challenges).

## 2. Exact Scope & Files to Create
- `crates/core_sim/src/scenario/scenario_runner.rs`:
  - Loads pure-integer scenario JSON (`objectives[]`, `triggers[]`, initial starting forces/cash/camera focus/locked tech overrides, disabling the Skirmish/Ranked `Deterministic Stalemate Detector` by default unless explicitly opted in via scenario JSON so methodical players in Tutorial/Campaign never hit an unintended stalemate draw, while keeping scenario AI commanders on `M06`'s `((tick as u64) + (player_slot as u64)).is_multiple_of(cadence)` slot-staggered schedule).
  - Evaluates deterministic `conditions[]` (`TickReached`, `AreaEntered`, `EntityCountBelow`, `EntityCountAtLeast`, `BuildingDestroyedOrCaptured`, `CashReached`, `PowerStateEquals`, `UnitTypeProduced`, `DoctrineResearched`, `BridgeOrDamStateChanged`).
  - Executes deterministic `actions[]` (`SpawnUnits`, `RevealZone`, `PlayTacComCue`, `SetObjectiveState`, `GrantGeneralPower`, `HighlightHudControl`, `SetAiProfile`, `TriggerDamOrBridgeEvent`, `EndMatch`).
  - Serializes 100% of trigger-fired flags, objective states, and active HUD highlights inside `Lz4Snapshot` (`<2 KB`) and hashes them inside `SplitSubHashes`.
- `data/scenarios/` (`7` complete playable pure-integer JSON files with localized string keys):
  1. `tutorial_00.json` (*Iron Horizon Boot Camp* on `official_scorched_wadi` — `ATC` guided onboarding: Deploy MCR, Power & Refinery, Barracks & Infantry, War Factory & Tanks, `DrawFormation` & `AttackMove`, `Radial Wheel`, destroy enemy outpost).
  2. `camp_atc_01.json` (*Operation Glass Lance* on `official_metro_crossing` — `ATC` combined-arms river crossing, repair destroyed bridge with `atc_field_sapper`, deploy `Helion` armor & `Strike Jets`).
  3. `camp_vid_01.json` (*Operation Iron Deluge* on `official_highland_hydro_dam` — `VID` heavy glacis assault, defend or breach the alpine hydro dam, thermobaric siege vs fortified garrison town).
  4. `camp_hfs_01.json` (*Operation Deep Vein* on `official_archipelago_strait` — `HFS` subterranean forward TBM tunnel ambush on connected landmass [zero `Deep_Naval` crossing], amphibious hover landing, `Salvage` economy, `Chameleon` stealth raid & unmanned `Breacher` strike).
  5. `chal_air_bastion.json` (*Challenge: Sky Bastion* — Beat `atc_vance_air_drone` on `official_metro_crossing` using combined AA `SAM`/`CIWS`/`EMCON`).
  6. `chal_iron_juggernaut.json` (*Challenge: Iron Juggernaut* — Beat `vid_kozlov_heavy_air` on `official_highland_hydro_dam` countering `Korsar` Air-Cruiser & `Goliath` armor push).
  7. `chal_swarm_frontier.json` (*Challenge: Swarm Frontier* — Beat `hfs_rook_tunnel_swarm` on `official_scorched_wadi` defending against forward TBM drills & `FPV` swarms).
- `godot_client/scripts/scenario_hud_overlay.gd` & Campaign/Challenge Mission Select menu scene — Consumes `RenderFrameBuffer::scenario_hud` (`ScenarioHudState` + `objectives[8]` + `highlight_control_hash`) and `PlayerHudTelemetry::match_outcome` directly from `IronHorizonSimBridge` to display primary/bonus objectives, glowing non-blocking `HighlightHudControl` tutorial callouts, and Mission Victory/Defeat summary screen.
- `crates/core_sim/tests/scenario_runner.rs` — Headless deterministic playthrough & Save/Reload verification for all `7` scenarios.

## 3. Strict Engineering Constraints
- Zero floats or runtime Lua/GDScript logic in `ScenarioRunner`—100% deterministic `#![no_std]` + `#![forbid(unsafe_code)]` pure-integer Rust inside `crates/core_sim/src/scenario/`.
- Every `unit_id`, `building_id`, `map_id`, and `control_id` referenced in all `7` scenarios must be cross-validated by `cargo xtask validate-ruleset` against `FactionRegistry`, `data/maps/`, and HUD control IDs!

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `cargo xtask validate-ruleset data/` validates all `7` scenarios with `0` dangling unit/map/control references.
2. `cargo build --workspace --release` + `cargo build --release -p core_sim --target aarch64-linux-android` + **3-Part Rust Zero-FP Gate** (`cargo clippy --workspace --all-targets -- -D warnings` + `cargo xtask check-determinism` + `cargo xtask check-zero-fp-obj`) pass cleanly.
3. `cargo test --workspace --release` passes `scenario_runner` and `extract_render_state_zero_heap_alloc`:
   - Drives `tutorial_00.json` from tick `0` to `Victory` via scripted `LockstepCommandView` inputs verifying every objective, `ScenarioHudState::highlight_control_hash`, `match_outcome`, and `PlayTacComCue` fires on exact expected ticks with **`0` `alloc`/`realloc` calls** (`CountingAllocator`) in `step_tick` and `extract_render_state`.
   - Loads and steps all `7` scenarios for `1,500+` ticks AND asserts `Save/Reload` `Lz4Snapshot` mid-scenario matches continuous execution bit-for-bit (`SplitSubHashes`).
4. Godot GPU smoke test (`xvfb-run -a` + `--audio-driver Dummy` under Mesa `lavapipe` `--rendering-method mobile` & `llvmpipe` `--rendering-driver opengl3 --rendering-method gl_compatibility`; if Xvfb/Mesa is absent, `--headless` runs non-GPU script checks only and MUST report the GPU gate as `BLOCKED` — never `PASSED`) opens Campaign/Challenge menu and boots `tutorial_00.json` cleanly with `0` `SHADER ERROR`/`SCRIPT ERROR`/`ERROR:` lines.

**Report exact scenario validation & test outputs, commit `M08` cleanly, then STOP and wait for Milestone 09 (`M09a` — `prompts/M09_vfx_audio_pixel_pipeline.md`).**
