# MILESTONE 06 (`P1`) — `4`-Layer Adaptive AI & `OfficialMapBuilder` (`4` Multi-Preset Maps + BFS Fairness Gate)

> **Wave 1 Finale — Milestone `M06` (Runs immediately AFTER `M04` Real-Device Gate, delivering full playable phone Skirmish before Wave 2)**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.2` Sections 1, 2, 4, 5, 6, 8) and inspect `crates/core_sim/src/pathfinding/` and `crates/core_sim/src/data/` before editing.

## 1. Role & Goal
Build the faction-agnostic **`4`-Layer Adaptive AI (`AiCommander4Layer`)** inside `crates/core_sim/src/ai/` and the deterministic **`OfficialMapBuilder`** (`crates/core_sim/src/maps/` + `cargo xtask gen-official-maps`) generating all **`4` official multi-preset maps** in canonical `TilePacked4B` + `LZ4` format with verified `BFS` fairness (`<=2` tiles path delta & `<=5%` resource value delta) and `Canonical MapHash (SHA-256)`. Completing M06 BEFORE M07 ensures the `AI-vs-AI` balance gate in M07 runs on real AI and real maps.

## 2. Exact Scope & Files to Create
- `crates/core_sim/src/ai/`:
  - `influence_map.rs` — Chunk-resolution (`16×16`) pure-integer threat, economic value, AA coverage, naval dominance, and fog-explored frontier heatmaps.
  - `counter_telemetry_30s.rs` — Tracks observed enemy armor classes, air altitude ratios, stealth sightings, and structure counts over a rolling `600`-tick (`30s`) window (strictly respecting AI's own `SensorGrid4Hz` — **zero map-hack cheating** on Standard difficulties!).
  - `ai_commander_4layer.rs` — Drives AI players strictly via standard `LockstepCommandView` emissions stored in a **pre-allocated fixed-capacity `FixedAiCommandBuffer`** (`[CommandHeader; 16]` + `[u32; 512]` flat `unit_ids` arena + `16` command slice descriptors, **`0` heap allocations during `step_tick` proven via `CountingAllocator`**! `0` direct world mutation, `0` hardcoded faction switches—discovers units, producers, `prerequisites`, and `Trait` roles directly from `FactionRegistry`!):
    1. *Layer 1 (Macro & Economy)*: Build-order planner respecting `Tech Tree`, `2`-tier Power safety, `Refinery`/Harvester saturation (`2` per node), `Natural` expansion timing, `Late-Econ` caps, `Superweapon` & `Doctrine` selection.
    2. *Layer 2 (Counter-Telemetry Production)*: Shifts production mix from `30s` counter telemetry (e.g., builds `SAM` vs `High-Alt`, `CIWS`/Recon vs `FPV`/Stealth, `ClearsCover` vs Garrisons, `Naval` only when `has_navigable_water`).
    3. *Layer 3 (Multi-Axis Combined Arms)*: Coordinates main push + flank squad + air strikes (`Auto-RTB`) + forward `HFS` TBM tunnel ambush placement (respecting connected non-`Deep_Naval` landmass constraint) / Bridge repair / Dam breach opportunity.
    4. *Layer 4 (Tactical Micro)*: Focus-fire wounded high-value targets, `EMCON` toggling on incoming `ARM`, retreating `<35%` HP expensive vehicles to repair auras, dodging artillery telegraphs, and unlocking/casting `3`-Tier Commander XP powers (`UnlockGeneralPower` + `CastGeneralPower`).
  - `5×5` Difficulty (`Recruit, Standard, Veteran, Brutal, Adaptive`) × Personality (`Balanced, ArmorSpearhead, AirDrone, SiegeTurtle, AmbushSwarm`) profiles + numerical Weather/Night modifiers.
- `crates/core_sim/src/data/canonical_map_hasher.rs` & `crates/core_sim/src/maps/official_map_builder.rs`:
  - Generates canonical `TilePacked4B` grids + `TerrainGrid` side-tables (dual-layer `BridgeSpanRecord[16]`, ramp/bridge orientation bits in `biome_slope`, multi-dam `DamBreachState[4]`), `lz4_flex`-compressed Base64 payloads, `3-Ring` supply nodes (`Home $36k`, `Natural $30k`, `Contested Rich $45k` / `Oil` / `Data`), Bridges, Dams, and `spawn_presets` (`1v1/2v2/4v4`), plus `BfsMapFairnessValidator` (`<=2` tiles path delta & `<=5%` value fairness) and pure-integer `SHA-256` `CanonicalMapHasher`.
- `data/maps/` (generated & committed deterministically as pure-integer JSON via `cargo xtask gen-official-maps`):
  1. `official_metro_crossing.json` (*River Metropolis*, `192×192`, `1v1/2v2`, navigable river + dual repairable dual-layer bridges).
  2. `official_scorched_wadi.json` (*Arid Canyon*, `128×128`, `1v1`, dry map — naval unloaded).
  3. `official_highland_hydro_dam.json` (*Alpine Dam*, `192×192`, `1v1/2v2`, breachable hydro dam + `u16` `BFS` flood basin).
  4. `official_archipelago_strait.json` (*Coastal Strait*, `256×256`, `2v2/4v4`, full land/air/sea combined theater).
- `crates/xtask` (`gen-official-maps` subcommand) — Reproducibly regenerates and validates all `4` official maps and their `SHA-256` canonical hashes.

## 3. Strict Engineering Constraints
- **Zero hardcoded faction IDs in `crates/core_sim/src/ai/`** — AI discovers capabilities solely via `FactionRegistry` (`domain`, `armor_class`, `weapons`, `traits`, `prerequisites`, `produced_by[]`).
- AI must emit valid `LockstepCommandView` commands via its pre-allocated `FixedAiCommandBuffer` (`0` heap allocations during `step_tick`!) through the exact same `VisibilityCommandGate` as human players (guaranteeing AI matches stay 100% deterministic in replays and multiplayer).
- Zero `f32`/`f64`, zero `HashMap`/`HashSet`, `#![no_std]` + `#![forbid(unsafe_code)]`; all AI state serializes inside `Lz4Snapshot`.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `cargo build --workspace --release` + `cargo build --release -p core_sim --target aarch64-linux-android` + **3-Part Rust Zero-FP Gate** (`cargo clippy --workspace --all-targets -- -D warnings` + `cargo xtask check-determinism` + `cargo xtask check-zero-fp-obj`) pass cleanly.
2. `cargo xtask gen-official-maps && cargo xtask validate-ruleset data/maps/` passes all `4` official maps.
3. `cargo test --workspace --release` passes ALL tests:
   - `official_maps_bfs_fairness_and_hash`: Validates all `4` maps across all `spawn_presets` (`1v1/2v2/4v4`) pass `<=2` tiles path delta, `<=5%` resource value delta, valid `TilePacked4B` + dual-layer bridge/dam/water flags, and deterministic `SHA-256` `CanonicalMapHash`.
   - `ai_four_layer_skirmish_determinism`: Runs full `AI vs AI` skirmishes (on `vertical_slice_mini.json` across `official_scorched_wadi` & `official_metro_crossing`), proving AI expands, builds `T1->T3`, uses combined arms, finishes matches cleanly, performs **`0` `alloc`/`realloc` calls during `step_tick` (`CountingAllocator`)** via `FixedAiCommandBuffer`, and passes `Save/Reload` bit-identity at tick `3,000`.
   - `godot_map_load_smoke`: Loads all `4` official maps in `godot_client` via **`xvfb-run -a`** with **`--audio-driver Dummy`** under BOTH Mesa **`lavapipe`** (`--rendering-method mobile`, NO `--headless`) and Mesa **`llvmpipe`** (`LIBGL_ALWAYS_SOFTWARE=1 --rendering-driver opengl3 --rendering-method gl_compatibility`, NO `--headless`; `--headless` secondary fallback only when Xvfb/Mesa is absent), checking stdout/stderr for `0` `SHADER ERROR`/`SCRIPT ERROR`/`ERROR:` lines and verifying dynamic `(map_w, map_h)` FoW textures, `TilePacked4B` `2.5D` pixel-textured 3D terrain chunks (`24 px` integer tier height), dual-layer bridges, water, and flood basin geometry build cleanly with real GPU Draw Calls **`> 0` and `<= 140`** and VRAM **`< 256 MiB`**.

**Report exact map fairness metrics, AI match telemetry, and test outputs, commit `M06` cleanly (completing Wave 1!), then STOP and wait for Wave 2 — Milestone 07 (`M07a`).**
