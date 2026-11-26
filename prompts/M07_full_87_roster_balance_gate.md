# MILESTONE 07 (`P1`) — Complete `87/87` Unit Roster, `45` Structures, `9` Sub-Commanders & 2-Tier `AI-vs-AI` CI Balance Gate

> **Read First**: Read `docs/SPEC.md` (Sections 2, 4, 5, 9 — especially the complete `87/87` Unit Blueprint Tables A/B/C and `9` Sub-Commander specs!) before editing.

## 1. Role & Goal
Author the complete, 100% original-IP pure-integer production rulesets (`data/factions/{atc,vid,hfs}.json`) covering all **`60` base units + `18` JSON `"extends"` swapped variants + `9` exclusive Tier-3 prototypes = `87` unit definitions**, **`14/15` structures per faction**, **`3` Superweapons (w/ explicit counterplay mitigation)**, **`9` Doctrines**, **`9` Sub-Commanders (`[8500, 11500]` bps)**, and **`3`-Tier Commander XP Powers**. Enforce **anti-reskin Signature Mechanic Unit Tests** and the **2-Tier Headless `AI-vs-AI` Balance Gate** in CI using M06's real AI and all `4` official maps.

## 2. Exact Scope & Files to Create/Update
- `data/factions/atc.json` — Complete Aegis Tactical Coalition (`20` base units, `6` `"extends"` variants, `3` exclusive prototypes, `15` structures, `atc_solaris_orbital_lance`, `3` Doctrines, `3` Sub-Commanders: Vance, Sterling, Kael).
- `data/factions/vid.json` — Complete Vanguard Iron Directorate (`20` base units, `6` `"extends"` variants, `3` exclusive prototypes, `15` structures, `vid_tremor_siege_salvo`, `3` Doctrines, `3` Sub-Commanders: Kozlov, Morozova, Chen).
- `data/factions/hfs.json` — Complete Horizon Frontier Syndicate (`20` base units, `6` `"extends"` variants, `3` exclusive prototypes, `15` structures, `hfs_eclipse_tectonic_swarm`, `3` Doctrines, `3` Sub-Commanders: Rook, Nyx, Kestrel).
- `data/general_powers.json` — Complete `3`-Tier Commander XP General Powers (`Tactical_Recon_Sweep`, `Field_Repair_Drones`, `Precision_Glide_Strike`, `Cluster_Mine_Drop`, `Tunnel_Ambush_Pod`, `HighAlt_Airborne_Drop`, `Bastion_Overdrive_Surge`, `EMP_Swarm_Overload`).
- `data/asset_manifest.json` — Update entries for all `87` unit definitions (confirming `18` `"extends"` variants reuse parent chassis meshes + trim/weapon overrides and only `9` exclusive prototypes declare unique prototype mesh IDs) + `45` structures.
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
2. `cmake --build build -j` + `clang-tidy` passes cleanly.
3. `ctest --test-dir build --output-on-failure` passes ALL Signature Mechanic tests, IP/Counter-Floor audits, AND both **Tier 1 (`[40%, 60%]`)** and **Tier 2 (`[38%, 62%]`)** `AI-vs-AI` balance gates!
4. Godot headless smoke test loads all `3` full faction packs & `9` Sub-Commanders cleanly with `0` missing `AssetManifest` entries.

**Report the full Tier 1 & Tier 2 win-rate table and signature test results, then STOP and wait for Milestone 08.**
