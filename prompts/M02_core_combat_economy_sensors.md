# MILESTONE 02 (`P0`) — `core_sim/` Complete RTS Engine, SAGE Traits, Sensors & Visibility Gate

> **Wave 1 — Sub-Sessions `M02a`, `M02b`, `M02c`**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.1` Sections 1, 2, 4, 5, 8) and inspect existing `core_sim/` code from `M01` before editing.

## Sub-Session Split (`git commit` after each passing sub-session)
- **`M02a` (`SparseSet/ECS` + `BalanceMatrix` + `FactionRegistry` + Economy & `2`-Tier Power)**: Implement `sparse_set.hpp`, `entity.hpp`, `balance_matrix.hpp/.cpp`, `data/balance_matrix.json`, `faction_registry.hpp/.cpp` (`"extends"` inheritance), and `economy_production.hpp/.cpp` (`15%` down-payment scaffold, `2`-tier power, `Overcharge`, hybrid `SetRallyPoint`, `2`-bay Harvester docking, MCR, Bridge repair, Victory/Defeat).
- **`M02b` (`SensorGrid4Hz` + `PerPlayerGhostMap` + `VisibilityCommandGate` + `Ballistics 384` + `AirfieldFSM`)**: Implement `sensor_grid_4hz.hpp/.cpp`, `per_player_ghost_map.hpp/.cpp`, `visibility_command_gate.hpp/.cpp`, `ballistics_384.hpp/.cpp`, and `airfield_fsm.hpp/.cpp` (`OrphanLoiter` & altitude AA matrix).
- **`M02c` (`TraitRegistry` + Complete `v4.1` `ExtractRenderState` + `vertical_slice_mini.json` + `2,000`-Tick Battle)**: Implement `trait_registry.hpp/.cpp` (SAGE traits), `render_state_view.hpp` (`v4.1` with `projectiles[384]`, `production_queues[32]`, `tactical_pings[16]`, `scenario_hud`, `Bit4: TotalBlackoutDroop`), `sim_world.hpp/.cpp`, `data/factions/vertical_slice_mini.json`, and full `2,000`-tick zero-alloc combat/save-reload tests.

---

## 1. Role & Goal
Build the complete deterministic RTS gameplay engine inside `core_sim/`: `FactionRegistry` (supporting `"extends"` variant inheritance, Tech Tree `prerequisites`, `produced_by`, `2` native weapons + `Fireport Proxy`), SAGE-style composable `Trait/Module` system, `BalanceMatrix`, `2`-tier Power system, Economy (`15%` down-payment scaffold, `2`-bay Harvester docking, hybrid `SetRallyPoint`), `SensorGrid4Hz` + `PerPlayerGhostMap`, `CmdAttackGhostFootprint` visibility gate, `3`-Tier Ballistics (`Max 384`, `APS/CIWS/EMCON`), `AirfieldFSM` (`OrphanLoiter` & altitude AA), `HFS` forward TBM Tunnels, `Veterancy`, `Superweapons`, `Doctrines`, `General Powers`, `Victory/Defeat`, and the complete `v4.1` zero-heap-allocation `ExtractRenderState` bridge API.

## 2. Exact Scope & Files to Create/Update
- `core_sim/include/iron_horizon/traits/trait_registry.hpp` & `.cpp` — Faction-agnostic C++20 composable Trait/Module implementations configured strictly via pure-integer JSON:
  - Weapon/Combat Traits: `BeamCascade`, `ChainJump`, `SelfDetonate`, `HazmatZone`, `EmpPulse`, `EmpSlow`, `InterceptOrdnance`, `TargetMark`, `AmbushFirstStrike`, `ArmHoming`.
  - Unit/Structure Traits: `CloakRule` (`mobile` vs `<=50%` speed, `60t`/`40t` fire reveal, `<=2.5t` proximity, `8–10t` detector), `TransportFireport` (`Fireport Proxy`), `HarvesterSpec`, `McrDeploy`, `SalvageDrop`, `TunnelNetwork` (`14s` forward drill in live `Visual`, `12` weight-slots, `12t` exit throttle), `SubterraneanBurrow`, `RadarSpoof`, `HoloDecoy`, `DroneBaySpawner`, `ShieldAura`, `ReactivePlating`, `InfiltrateTag`.
  - Superweapon/Power Traits: `SweepingBeam`, `StaggeredSalvo`, `SpawnLoiterers`, `ReconSweep`, `FieldRepairDrones`, `GlideStrike`, `ClusterMineDrop`, `TunnelAmbushPod`, `AirborneDrop`, `BastionOverdrive`, `EmpSwarmOverload`, plus hook for `v1.1` `CyberOverride`.
- `core_sim/include/iron_horizon/data/`:
  - `balance_matrix.hpp/.cpp` & `data/balance_matrix.json` (exact `v4.1` pure-integer schema).
  - `faction_registry.hpp/.cpp` — Loads pure-int faction packs with full `"extends"` inheritance resolution, Tech Tree `prerequisites[]` & `produced_by` validation, `Sub-Commander` `[8500, 11500]` bps modifiers, and `Baseline Counter Floor` validator.
- `core_sim/include/iron_horizon/world/`:
  - `sparse_set.hpp`, `entity.hpp` (`<=2` native weapon slots + `Fireport Proxy`, squad alive count, veterancy rank `0..3`), `sim_world.hpp/.cpp` implementing `ISimulationWorld`.
  - `economy_production.hpp/.cpp` — `Place-First Auto-Scaffold` (`15%` immediate non-refundable down-payment, `15%->100%` HP ramp, proportional starvation split, `80% * paid * hp_ratio` cancel refund), `Auto Round-Robin`, Hybrid `SetRallyPoint` (category default + per-building override), `2`-bay Harvester docking + `3`-slot Supply Nodes, `2`-Tier Power (`Low Power` `-40%` prod / `-50%` Late-Econ / `50%` energy defense RoF / visual-only minimap vs `Total Blackout` `100%` defense disable + `-15°` droop flag / `-60%` prod), `Overcharge`, `Sell`, `MCR` Pack/Unpack, Engineer capture & `$500/12s` Bridge repair, Victory/Defeat + `90s` anti-hide reveal.
- `core_sim/include/iron_horizon/combat/`:
  - `sensor_grid_4hz.hpp/.cpp` & `per_player_ghost_map.hpp/.cpp` — `Visual / Radar / Thermal / EW_Jam` bitmasks, high-ground `+15%` sight / `+10%` range, elevation/building/smoke occlusion, stealth reveal rules, `Frozen Ghosts` updating strictly on `Visual`.
  - `ballistics_384.hpp/.cpp` — `Hitscan`, `DirectApOccluded` (`1.5m` infantry mini-splash), `BallisticArc` (`AttackGround` hits stealthed units at 100%), `Max 384` pool + overflow `Delayed-Tick Hitscan`, `Zero-RNG` `APS` & `CIWS` `intercept_hp`, `EMCON >2.5t` `ARM` deflection, `25%` allied artillery splash / `50%` SW self-damage.
  - `airfield_fsm.hpp/.cpp` — `4`-pad `5`-state FSM, `Low-Alt` vs `High-Alt` targeting (`CIWS` hits `Low-Alt` hulls + intercepts `High-Alt` ordnance only; `SAM/MANPADS` hit both hulls), `OrphanLoiter` over nearest friendly structure on Airfield loss.
- `core_sim/include/iron_horizon/serialization/`:
  - `visibility_command_gate.hpp/.cpp` — Enforces `(Visual | Radar)` gate on `AttackEntity` (rejects hidden targets as `NoOp`), routes scouted ghost structures to `CmdAttackGhostFootprint` (locks live target only upon live visibility confirmation, leaking `0` fog info if already sold/destroyed).
  - `render_state_view.hpp` — Exact `v4.1` ABI structs from `docs/SPEC.md` Section 8: `RenderEntityPacked` (including **`Bit4: TotalBlackoutDroop`** distinct from `Bit3: LowPowerDim` and `Bit2: EmpDisabled`), `RenderProjectilePacked`, `ProductionQueueSlot`, `TacticalPingEvent`, `ScenarioObjectiveView`, `ScenarioHudState`, `SimVfxEvent`, `SimAudioEvent`, `PlayerHudTelemetry`, and `RenderFrameBuffer`. Implemented in `SimWorld::ExtractRenderState(viewer_slot, out)` populating **`entities[1024]`, `projectiles[384]`, `radar_blips[600]`, `fow_r8_grid[w*h]`, `vfx_events[512]`, `audio_events[128]`, `production_queues[32]`, `tactical_pings[16]`, `hud`, and `scenario_hud`** strictly viewer-filtered with **Zero Heap Allocation per Tick (`0` calls to `operator new`)**.
- `data/factions/vertical_slice_mini.json` — Clean 2-faction (`atc` vs `vid`, `8` units + `8` buildings each) vertical-slice test ruleset so M02 & M03 verify end-to-end gameplay cleanly without hardcoding any faction IDs!

## 3. Strict Engineering Constraints
- Zero hardcoded faction `enum`/`switch` in `core_sim/` (all behaviors via `TraitRegistry`).
- `ExtractRenderState` and `StepTick` must perform **0 heap allocations** (verified in unit tests with custom global `operator new` counter!).
- Every subsystem's entire mutable state must serialize inside `Lz4Snapshot` with zero forgotten transient timers.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `cmake --build build -j` + **3-Part Zero-FP Gate** (`python3 tools/check_determinism_ast.py core_sim/` + `objdump` `0`-FP check on `libcore_sim.a` + `clang-tidy`) passes with `0` errors/warnings.
2. `python3 tools/validate_ruleset.py data/` passes cleanly.
3. `ctest --test-dir build --output-on-failure` passes ALL new & prior tests:
   - `VisibilityGateAndGhostFootprint`: Attacking unscouted mobile/structure outside `(Visual|Radar)` becomes `NoOp`; attacking a `Frozen Ghost` marches and reveals `0` info if sold; `ExtractRenderState` never emits unvisible enemies or hidden enemy projectiles.
   - `ExtractRenderStateZeroHeapAlloc`: Asserts `0` calls to `operator new` across `100` consecutive `ExtractRenderState` invocations AND validates live population of `entities`, `projectiles[<=384]`, `production_queues[<=32]`, `tactical_pings[<=16]`, `fow_r8_grid`, `hud`, and `scenario_hud`.
   - `TwoTierPowerAndStealthRules`: Verifies `Low Power` (`-40%` prod, `50%` energy RoF, `Bit3: LowPowerDim`, NO `Bit4: TotalBlackoutDroop`) vs `Total Blackout` (`0%` energy RoF, `Bit4: TotalBlackoutDroop` set, `-60%` prod); verifies `Infiltrator` mobile cloak vs `Chameleon <=50%` speed, `60t`/`40t` fire reveal, `<=2.5t` proximity, and `AttackGround` damaging stealthed targets.
   - `AirfieldOrphanLoiterAndAltitudeAA`: Verifies `CIWS` intercepts `High-Alt` missiles without damaging `High-Alt` jets, `SAM` hits `High-Alt`, and destroying an Airfield transitions airborne jets to `OrphanLoiter` over nearest friendly structure.
   - `EconomyScaffoldHarvesterTunnel`: Verifies `15%` down-payment, `2`-bay Harvester docking without deadlock, `HFS` `14s` forward tunnel drill + `12`-slot cap + `12t` exit throttle, and Hybrid `SetRallyPoint`.
   - `FullCombatSaveReload2000Ticks`: Live `ATC vs VID` mini-battle with Economy, Production, Airfield, Projectiles, Sensors, Stealth, and Veterancy — continuous `2,000` ticks == save/reload at tick `1,000` bit-for-bit (`SplitSubHashes` match) AND **`<= 3.0 ms` in CI (`<= 1.2 ms` on local reference benchmark) AND `0` heap allocations during `StepTick`** at `600` entities!

**Report exact test & benchmark results, commit `M02a` / `M02b` / `M02c` cleanly, then STOP and wait for Milestone 03 (`M03a` — `prompts/M03_godot_25d_pixel_desktop_slice.md`).**
