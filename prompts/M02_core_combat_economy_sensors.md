# MILESTONE 02 (`P0`) — `core_sim/` Complete RTS Engine, SAGE Traits, Sensors & Visibility Gate

> **Read First**: Read `docs/SPEC.md` and inspect existing `core_sim/` code from `M01` before editing.

## 1. Role & Goal
Build the complete deterministic RTS gameplay engine inside `core_sim/`: `FactionRegistry` (supporting `"extends"` variant inheritance, Tech Tree `prerequisites`, `produced_by`, `2` native weapons + `Fireport Proxy`), SAGE-style composable `Trait/Module` system, `BalanceMatrix`, `2`-tier Power system, Economy (`15%` down-payment scaffold, `2`-bay Harvester docking, hybrid `SetRallyPoint`), `SensorGrid4Hz` + `PerPlayerGhostMap`, `CmdAttackGhostFootprint` visibility gate, `3`-Tier Ballistics (`Max 384`, `APS/CIWS/EMCON`), `AirfieldFSM` (`OrphanLoiter` & altitude AA), `HFS` forward TBM Tunnels, `Veterancy`, `Superweapons`, `Doctrines`, `General Powers`, `Victory/Defeat`, and the zero-heap-allocation `ExtractRenderState` bridge API.

## 2. Exact Scope & Files to Create/Update
- `core_sim/include/iron_horizon/traits/trait_registry.hpp` & `.cpp` — Faction-agnostic C++20 composable Trait/Module implementations configured strictly via pure-integer JSON:
  - Weapon/Combat Traits: `BeamCascade`, `ChainJump`, `SelfDetonate`, `HazmatZone`, `EmpPulse`, `EmpSlow`, `InterceptOrdnance`, `TargetMark`, `AmbushFirstStrike`, `ArmHoming`.
  - Unit/Structure Traits: `CloakRule` (`mobile` vs `<=50%` speed, `60t`/`40t` fire reveal, `<=2.5t` proximity, `8–10t` detector), `TransportFireport` (`Fireport Proxy`), `HarvesterSpec`, `McrDeploy`, `SalvageDrop`, `TunnelNetwork` (`14s` forward drill in live `Visual`, `12` weight-slots, `12t` exit throttle), `SubterraneanBurrow`, `RadarSpoof`, `HoloDecoy`, `DroneBaySpawner`, `ShieldAura`, `ReactivePlating`, `InfiltrateTag`.
  - Superweapon/Power Traits: `SweepingBeam`, `StaggeredSalvo`, `SpawnLoiterers`, `ReconSweep`, `FieldRepairDrones`, `GlideStrike`, `ClusterMineDrop`, `TunnelAmbushPod`, `AirborneDrop`, `BastionOverdrive`, `EmpSwarmOverload`, plus hook for `v1.1` `CyberOverride`.
- `core_sim/include/iron_horizon/data/`:
  - `balance_matrix.hpp/.cpp` & `data/balance_matrix.json` (exact v4.0 schema).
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
  - `render_state_view.hpp` — Exact `RenderFrameBuffer`, `RenderEntityPacked`, `SimVfxEvent`, `SimAudioEvent`, `PlayerHudTelemetry` from `docs/SPEC.md`, implemented in `SimWorld::ExtractRenderState` with **Zero Heap Allocation per Tick**.
- `data/factions/vertical_slice_mini.json` — Clean 2-faction (`atc` vs `vid`, `8` units + `8` buildings each) vertical-slice test ruleset so M02 & M03 verify end-to-end gameplay cleanly without hardcoding any faction IDs!

## 3. Strict Engineering Constraints
- Zero hardcoded faction `enum`/`switch` in `core_sim/` (all behaviors via `TraitRegistry`).
- `ExtractRenderState` must perform **0 heap allocations** (verified in unit test with custom global `operator new` counter!).
- Every subsystem's entire mutable state must serialize inside `Lz4Snapshot` with zero forgotten transient timers.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `cmake --build build -j` + `clang-tidy` passes with `0` errors/warnings.
2. `python3 tools/validate_ruleset.py data/` passes cleanly.
3. `ctest --test-dir build --output-on-failure` passes ALL new & prior tests:
   - `VisibilityGateAndGhostFootprint`: Attacking unscouted mobile/structure outside `(Visual|Radar)` becomes `NoOp`; attacking a `Frozen Ghost` marches and reveals `0` info if sold; `ExtractRenderState` never emits unvisible enemies.
   - `ExtractRenderStateZeroHeapAlloc`: Asserts `0` calls to `operator new` across `100` consecutive `ExtractRenderState` invocations.
   - `TwoTierPowerAndStealthRules`: Verifies `Low Power` (`-40%` prod, `50%` energy RoF, no droop flag) vs `Total Blackout` (`0%` energy RoF, `EmpDisabled/Droop` flag, `-60%` prod); verifies `Infiltrator` mobile cloak vs `Chameleon <=50%` speed, `60t`/`40t` fire reveal, `<=2.5t` proximity, and `AttackGround` damaging stealthed targets.
   - `AirfieldOrphanLoiterAndAltitudeAA`: Verifies `CIWS` intercepts `High-Alt` missiles without damaging `High-Alt` jets, `SAM` hits `High-Alt`, and destroying an Airfield transitions airborne jets to `OrphanLoiter` over nearest friendly structure.
   - `EconomyScaffoldHarvesterTunnel`: Verifies `15%` down-payment, `2`-bay Harvester docking without deadlock, `HFS` `14s` forward tunnel drill + `12`-slot cap + `12t` exit throttle, and Hybrid `SetRallyPoint`.
   - `FullCombatSaveReload2000Ticks`: Live `ATC vs VID` mini-battle with Economy, Production, Airfield, Projectiles, Sensors, Stealth, and Veterancy — continuous `2,000` ticks == save/reload at tick `1,000` bit-for-bit (`SplitSubHashes` match) AND `<= 1.2 ms`/tick at `600` entities!

**Report exact test & benchmark results, then STOP and wait for Milestone 03.**
