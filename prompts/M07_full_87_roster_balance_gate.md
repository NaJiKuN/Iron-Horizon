# MILESTONE 07 (`P1`) — Complete `149/149` Canonical Entities (`87` Units + `48` Structures + `14` Neutral/Sub), `9` Sub-Commanders & 2-Tier `AI-vs-AI` Balance Gate

> **Wave 2 — Sub-Sessions `M07a` & `M07b`**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.2` Sections 2, 4, 5 [complete Tables A–E = `149/149` canonical IDs!], 9) before editing.

## Sub-Session Split (`git commit` after each passing sub-session)
- **`M07a` (`atc/vid/hfs.json` + Neutral/Sub Registry = Full `149/149` Entities + `test_signature_mechanics`)**: Author `data/factions/{atc,vid,hfs}.json` (`87` units + `48` structures), `data/neutral_and_sub_entities.json` (`14` canonical neutral/sub-entities from `SPEC.md` §5 Part E), `data/general_powers.json`, update `data/asset_manifest.json` (`149/149` `2.5D` `10`-atlas bindings), and pass `test_signature_mechanics.cpp` + IP/Counter-Floor/`149`-ID parity audits + Godot manifest load.
- **`M07b` (2-Tier `AI-vs-AI` Balance Gate + Human Battle-Report Review)**: Run `test_ai_balance_gate.cpp` across all `4` official maps (Tier 1 `[40%, 60%]` & Tier 2 `[38%, 62%]`), emit per-matchup battle telemetry reports (unit composition, win ticks, economy curves, trait activations) for human review so balance preserves distinct faction identity, and wire into `.github/workflows/ci.yml`.

---

## 1. Role & Goal
Author the complete, 100% original-IP pure-integer production rulesets covering all **`149/149` canonical entities** defined in `docs/SPEC.md` §5 (**`87` faction units** = `60` base + `18` `"extends"` variants + `9` exclusive prototypes; **`48` faction structures** = `45` buildable + `3` Command HQs from MCR; and **`14` neutral & spawned sub-entities** — `0` entity slots wasted on static `TilePacked4B` rubble!), **`3` Superweapons (w/ explicit counterplay mitigation)**, **`9` Doctrines**, **`9` Sub-Commanders (`[8500, 11500]` bps)**, and **`3`-Tier Commander XP Powers**. Enforce **anti-reskin Signature Mechanic Unit Tests** and the **2-Tier Headless `AI-vs-AI` Balance Gate** in CI using M06's real AI and all `4` official maps.

## 2. Exact Scope & Files to Create/Update
- `data/factions/atc.json` — Complete Aegis Tactical Coalition (`20` base units, `6` `"extends"` variants, `3` exclusive prototypes, `16` structures incl. `atc_command_hq`, `atc_solaris_orbital_lance`, `3` Doctrines, `3` Sub-Commanders: Vance, Sterling, Kael).
- `data/factions/vid.json` — Complete Vanguard Iron Directorate (`20` base units, `6` `"extends"` variants, `3` exclusive prototypes, `16` structures incl. `vid_command_hq`, `vid_tremor_siege_salvo`, `3` Doctrines, `3` Sub-Commanders: Kozlov, Morozova, Chen).
- `data/factions/hfs.json` — Complete Horizon Frontier Syndicate (`20` base units, `6` `"extends"` variants, `3` exclusive prototypes, `16` structures incl. `hfs_command_hq`, `hfs_eclipse_tectonic_swarm`, `3` Doctrines, `3` Sub-Commanders: Rook, Nyx, Kestrel).
- `data/neutral_and_sub_entities.json` — Exact `14` canonical neutral & spawned sub-entities (`neutral_ore_standard`, `neutral_ore_rich`, `tech_oil_derrick`, `tech_data_uplink`, `neutral_bridge_span`, `neutral_hydro_dam`, `civ_garrison_2x2`, `civ_garrison_3x3`, `sub_salvage_crate`, `sub_pegasus_micro_drone`, `sub_eclipse_holo_decoy`, `sub_eclipse_loiter_warhead`, `sub_cluster_mine`, `sub_airborne_dropship`).
- `data/general_powers.json` — Complete `3`-Tier Commander XP General Powers (`Tactical_Recon_Sweep`, `Field_Repair_Drones`, `Precision_Glide_Strike`, `Cluster_Mine_Drop`, `Tunnel_Ambush_Pod`, `HighAlt_Airborne_Drop`, `Bastion_Overdrive_Surge`, `EMP_Swarm_Overload`).
- `data/asset_manifest.json` — Complete entries for all **`149/149` canonical entities** mapped into the `10` logical atlases (confirming `18` `"extends"` variants set `extends_visual_hull` reusing parent hull frames + turret/trim overrides, unclipped structure frame sizes `64×64..208×192`, and entity-center `[0,0,0]` `_cm` sockets).
- `core_sim_tests/test_signature_mechanics.cpp` — **Anti-Reskin Verification Suite**: Explicitly tests every signature mechanic in `core_sim/` to guarantee zero copy-pasted generic tanks:
  - `ATC`: `BeamCascade` splitting (`atc_helion_beam_tank`, `atc_vanguard_prism_mbt`, `atc_helios_citadel_tank`), `DroneBaySpawner` (`atc_pegasus_drone_carrier`), `Solaris Orbital Lance` sweeping beam + `Shroud/Bastion` `-40%` mitigation.
  - `VID`: `ChainJump` electromagnetics (`vid_magnetar_arc_colossus` + `Grid_Overclock` `+1` jump), `ReactivePlating` (`vid_ursus_era_mbt`), `HazmatZone` + `ClearsCover` (`vid_inferno_thermo_mlrs`, `vid_volcano_siege_howitzer`), `Korsar` slow `Low-Alt` dreadnought, `Tremor Cruise Salvo` `CIWS` warhead interception (`-33%`).
  - `HFS`: Forward `14s` `TBM` seismic tunnel drill + `12`-slot cap + `12t` exit throttle, `SelfDetonate` (`hfs_breacher_rover` + `HazmatZone` variant), `Salvage` drop & tier plating, `Chameleon` `<=50%` speed cloak + `HoloDecoy` + `RadarSpoof`, `SubterraneanBurrow` (`hfs_termite_assault_borer`), `Eclipse Tectonic Swarm` `CIWS/EMP` mitigation (`<=45%`).
  - **IP & Baseline Counter Floor Audit Test**: Scans all JSONs asserting `0` legacy trademark strings, every Sub-Commander modifier strictly in `[8500, 11500]` bps, `"extends"` resolution produces `87/87` valid units, and every faction/Sub-Commander satisfies all `5` Baseline Counter Floor pillars.
- `core_sim_tests/test_ai_balance_gate.cpp` & `.github/workflows/ci.yml` update:
  - **Tier 1 Balance Gate**: Round-robin headless `AI-vs-AI` matches (`ATC` vs `VID` vs `HFS`) across `official_scorched_wadi`, `official_metro_crossing`, `official_highland_hydro_dam`, and `official_archipelago_strait` -> asserts each base faction win rate is strictly inside **`[40%, 60%]`**.
  - **Tier 2 Balance Gate**: Headless `AI-vs-AI` matches covering all `9` Sub-Commanders -> asserts each Sub-Commander win rate is strictly inside **`[38%, 62%]`**.

## 3. Strict Engineering Constraints
- **100% pure integers** in all JSON files (validated by `tools/validate_ruleset.py` & `PureIntJson`).
- Do NOT game the balance gate by flattening factions into identical stats—signature mechanic unit tests must pass alongside balanced win rates!
- Tune JSON numbers iteratively if any faction/Sub-Commander falls outside its win-rate band, documenting exact adjustments.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `python3 tools/validate_ruleset.py data/` passes with `0` errors across all `87` units & `45` structures.
2. `cmake --build build -j` + **3-Part Zero-FP Gate** (`python3 tools/check_determinism_ast.py core_sim/` + `objdump` `0`-FP check on `libcore_sim.a` + `clang-tidy`) passes cleanly.
3. `ctest --test-dir build --output-on-failure` passes ALL Signature Mechanic tests, IP/Counter-Floor audits, AND both **Tier 1 (`[40%, 60%]`)** and **Tier 2 (`[38%, 62%]`)** `AI-vs-AI` balance gates, producing a readable per-matchup battle telemetry report for human review!
4. Godot headless smoke test loads all `3` full faction packs & `9` Sub-Commanders cleanly with `0` missing `AssetManifest` pixel atlas entries.

**Report the full Tier 1 & Tier 2 win-rate table, battle-report highlights for human review, and signature test results, commit `M07a` / `M07b` cleanly, then STOP and wait for Milestone 08.**
