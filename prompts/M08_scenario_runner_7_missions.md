# MILESTONE 08 (`P1`) — Deterministic `ScenarioRunner` & `7` Complete Playable Scenarios

> **Read First**: Read `docs/SPEC.md` (Sections 1, 6, 8) and inspect `core_sim/world/` and `godot_client/scripts/hud_controller.gd` before editing.

## 1. Role & Goal
Implement the pure-integer deterministic **`ScenarioRunner`** inside `core_sim/scenario/` (fully serialized in `Lz4BinarySnapshot` for save/load & replay parity), wire HUD objective/highlight & `TAC-COM` cue events through `RenderFrameBuffer`, and author all **`7` complete, playable, verified single-player scenarios** (`1` Interactive Tutorial + `3` Faction Campaign Operations + `3` Sub-Commander Tactical Challenges).

## 2. Exact Scope & Files to Create
- `core_sim/include/iron_horizon/scenario/scenario_runner.hpp` & `.cpp`:
  - Loads pure-integer scenario JSON (`objectives[]`, `triggers[]`, initial starting forces/cash/camera focus/locked tech overrides).
  - Evaluates deterministic `conditions[]` (`TickReached`, `AreaEntered`, `EntityCountBelow`, `EntityCountAtLeast`, `BuildingDestroyedOrCaptured`, `CashReached`, `PowerStateEquals`, `UnitTypeProduced`, `DoctrineResearched`, `BridgeOrDamStateChanged`).
  - Executes deterministic `actions[]` (`SpawnUnits`, `RevealZone`, `PlayTacComCue`, `SetObjectiveState`, `GrantGeneralPower`, `HighlightHudControl`, `SetAiProfile`, `TriggerDamOrBridgeEvent`, `EndMatch`).
  - Serializes 100% of trigger-fired flags, objective states, and active HUD highlights inside `Lz4BinarySnapshot` (`<2 KB`) and hashes them inside `SplitSubHashes`.
- `data/scenarios/` (`7` complete playable pure-integer JSON files with localized string keys):
  1. `tutorial_00.json` (*Iron Horizon Boot Camp* on `official_scorched_wadi` — `ATC` guided onboarding: Deploy MCR, Power & Refinery, Barracks & Infantry, War Factory & Tanks, `DrawFormation` & `AttackMove`, `Radial Wheel`, destroy enemy outpost).
  2. `camp_atc_01.json` (*Operation Glass Lance* on `official_metro_crossing` — `ATC` combined-arms river crossing, repair destroyed bridge with `atc_field_sapper`, deploy `Helion` armor & `Strike Jets`).
  3. `camp_vid_01.json` (*Operation Iron Deluge* on `official_highland_hydro_dam` — `VID` heavy glacis assault, defend or breach the alpine hydro dam, thermobaric siege vs fortified garrison town).
  4. `camp_hfs_01.json` (*Operation Deep Vein* on `official_archipelago_strait` — `HFS` subterranean forward TBM tunnel ambush, `Salvage` economy, `Chameleon` stealth raid & unmanned `Breacher` strike).
  5. `chal_air_bastion.json` (*Challenge: Sky Bastion* — Beat `atc_vance_air_drone` on `official_metro_crossing` using combined AA `SAM`/`CIWS`/`EMCON`).
  6. `chal_iron_juggernaut.json` (*Challenge: Iron Juggernaut* — Beat `vid_kozlov_heavy_air` on `official_highland_hydro_dam` countering `Korsar` Air-Cruiser & `Goliath` armor push).
  7. `chal_swarm_frontier.json` (*Challenge: Swarm Frontier* — Beat `hfs_rook_tunnel_swarm` on `official_scorched_wadi` defending against forward TBM drills & `FPV` swarms).
- `godot_client/scripts/scenario_hud_overlay.gd` & Campaign/Challenge Mission Select menu scene — Displays primary/bonus objectives, glowing non-blocking `HighlightHudControl` tutorial callouts, and Mission Victory/Defeat summary screen.
- `core_sim_tests/test_scenario_runner.cpp` — Headless deterministic playthrough & Save/Reload verification for all `7` scenarios.

## 3. Strict Engineering Constraints
- Zero floats or runtime Lua/GDScript logic in `ScenarioRunner`—100% deterministic pure-integer C++20 inside `core_sim/scenario/`.
- Every `unit_id`, `building_id`, `map_id`, and `control_id` referenced in all `7` scenarios must be cross-validated by `tools/validate_ruleset.py` against `FactionRegistry`, `data/maps/`, and HUD control IDs!

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `python3 tools/validate_ruleset.py data/` validates all `7` scenarios with `0` dangling unit/map/control references.
2. `cmake --build build -j` + `clang-tidy` passes cleanly.
3. `ctest --test-dir build --output-on-failure` passes `ScenarioRunnerTests`:
   - Drives `tutorial_00.json` from tick `0` to `Victory` via scripted `LockstepCommandView` inputs verifying every objective, `HighlightHudControl`, and `PlayTacComCue` fires on exact expected ticks.
   - Loads and steps all `7` scenarios for `1,500+` ticks AND asserts `Save/Reload` `Lz4Snapshot` mid-scenario matches continuous execution bit-for-bit (`SplitSubHashes`).
4. Godot headless smoke test opens Campaign/Challenge menu and boots `tutorial_00.json` cleanly with `0` errors.

**Report exact scenario validation & test outputs, then STOP and wait for Milestone 09.**
