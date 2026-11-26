# MILESTONE 09 (`P1`) — `Vulkan Mobile` VFX, `Protected <=24ch` Audio Engine, `2D Codex` & Blender Kitbash/PBR Pipeline

> **Read First**: Read `docs/SPEC.md` (Sections 1, 2, 3, 4, 9) and inspect `godot_client/shaders/`, `data/asset_manifest.json`, and `sim_bridge_gdext/` before editing.

## 1. Role & Goal
Complete the audiovisual polish layer and 2-Layer Art/Audio Pipeline: `Vulkan Mobile` 3-bucket VFX flipbooks, `1–2` DC beam/tracer ribbons, craters/rubble/water wakes/flood visuals, `3` Superweapon spectacles, `Protected <=24ch` spatial audio mixer (`Opus 48 kHz` + real-time DSP `Radio Squelch Bus`, `100ms Lease` `CIWS`, `Ricochet`, `0.4s` whistle, `0.15s` `Vacuum Duck`, `FoW Audio Gate`, `9` Sub-Commander taunt policies), bilingual `AR + EN` localization (`data/i18n/`), `2D` Tactical `Codex`, and **`tools/blender_glb_pipeline/`** (Layer-1 procedural military kitbash generator + Layer-2 commercial studio PBR `PartMask` / `RGBA16F VAT` exporter).

## 2. Exact Scope & Files to Create
- `godot_client/shaders/` & `sim_bridge_gdext/src/vfx_renderer.hpp/.cpp`:
  - **3-Bucket `Flipbook` `MultiMesh`**: `Additive VFX` (thermal-governed), `Alpha Cosmetic` (thermal-governed & hidden in Strategic Zoom), and `Persistent Tactical Zones` (smoke, radiation, `HazmatZone` — **immune to thermal culling**).
  - **Instanced Ribbons (`1–2` DC)**: `Tracers`, `ATGM/SAM` smoke trails, `CIWS` streams, cascading `Helion Beam`, chained `Arc-Rail` lightning bolts, `EMP` shockwaves, plus ground light-splash decals.
  - **Battlefield Scars & Spectacles**: Normal-aligned Scorch/Crater `MultiMesh` ring buffer (`128/256`), `Water Wakes` `MultiMesh`, destruction sink + permanent Rubble swap, `64–128` turret pop-off parabolic arcs, single `Vertex-Scrolled` weather volume, FoW-gated Night Headlights (**off for `optical_stealth`; enemy cones strictly inside `Visual Bitmask`**), `Competitive Clarity Mode` toggle, and `3` full Superweapon spectacles (`Solaris Orbital Lance` sweeping sky-beam + `DirectionalLight3D` pulse, `Tremor Cruise Salvo` 3-stage impacts + hazmat fire, `Eclipse Tectonic Swarm` ground fissure + 12 warhead dives).
- `godot_client/audio/` & `godot_client/scripts/protected_audio_mixer.gd`:
  - Godot `AudioBusLayout` enforcing **`Protected <=24ch`** budget (`4ch` `TAC-COM`, `2ch` Unit Barks `3.5s` CD, `18ch` Combat SFX `±5%` pitch + ducking over `3` adaptive faction music suites `Peace / Tension / Combat`, Master `80 Hz` HPF + Limiter, `Combat_Near` dry + `Combat_Far` `2.2 kHz` LPF, and real-time DSP **`Radio Squelch Bus`**).
  - Implements `Acoustic Cluster Aggregation` (`16×16` chunk / `60ms`), `Command Room Mix` in Strategic Zoom, strict **`FoW Audio Gate`** (enemy SFX strictly inside `Visual Bitmask`, except global Superweapon sirens & visible impacts), `100ms Lease` `CIWS` loops (`max 2` -> `Spin-Down Tail`), `LOD0` local-attacker `Ricochet Ping` (`<=5000 bps`, `1.5s` CD), `0.4s` aggregated artillery whistle (`1`/chunk in Visual), `0.15s` pre-detonation `Vacuum Duck` (`-10 dB` on Combat/Music, `10s` CD), and `9` Sub-Commander taunt rationing (`6` offline triggers `>=25s` CD; Online PvP = `Intro + Superweapon` only; `Mute Taunts` + muted in `Competitive Clarity`).
  - Clean `AssetManifest` audio resolver: plays `Opus 48 kHz` studio files from `pad_audio_pack/` when present, falling back to procedural PCM SFX + clean radio chime/subtitles when studio voice recordings aren't mounted yet.
- `data/i18n/en.json` & `data/i18n/ar.json` — Complete English + Arabic (`RTL`) localization tables covering UI, HUD, `87` unit names/roles, `45` buildings, `9` Sub-Commanders, `9` Doctrines, `7` Scenarios, and `2D Codex` counter tips.
- `godot_client/scenes/codex_2d.tscn` & `scripts/codex_controller.gd` — Data-driven `2D` Tactical `Codex` dynamically reading `FactionRegistry` + `balance_matrix.json` (zero hardcoded unit tables!) displaying live stats, Tech Tree links, and `7x8` counter matchups.
- `tools/blender_glb_pipeline/`:
  - `generate_kitbash_pack.py` — Layer-1 headless Blender Python generator creating crisp, silhouette-distinct military PBR `.glb` meshes (tanks, IFVs, artillery, colossi, gunships, swept-wing jets, hovercraft, ships, factories, turrets, radar domes) with baked `Vertex PartMask` & pivots for all base + prototype archetypes, automatically updating `data/asset_manifest.json`!
  - `export_pbr_partmask_vat.py` — Layer-2 studio asset validator & exporter baking `Vertex PartMask`, local pivots, `LOD0`/`LOD1` decimation, `ASTC` texture compression profiles, and `RGBA16F` infantry VAT textures.

## 3. Strict Engineering Constraints
- **Honest Asset Boundary**: Never fabricate fake empty `.ogg` files or bloat git with huge binary stubs; generate lightweight clean procedural combat PCM stand-ins (`<1 MB` total) + complete `AssetManifest` bindings for `pad_pbr_pack/` and `pad_audio_pack/`.
- Maintain **`<=220` Mid / `<=280` High** Draw Calls and **`<450`/`<650 MB`** VRAM even during simultaneous Superweapon + heavy combat stress tests!

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `python3 tools/validate_ruleset.py data/` verifies 100% `AR` and `EN` key parity (`0` missing translation keys across all `87` units, `45` structures, and `7` scenarios).
2. `godot --headless --path godot_client -s tests/run_vfx_audio_codex_test.gd` verifies:
   - All `3` Superweapon spectacles, `Persistent Tactical Zones`, and thermal governor step-down (proving `Persistent Tactical Zones` are NEVER culled while cosmetic particles throttle).
   - `Protected24ChMixer` channel caps (`<=4` TAC-COM, `<=2` Barks, `<=18` SFX), `FoW Audio Gate` (drops enemy audio outside `Visual`), `100ms Lease` CIWS spin-down, `Vacuum Duck`, and `Online PvP` taunt rationing.
   - `2D Codex` renders all `87` units & `45` structures dynamically from JSON with `0` errors in both `AR (RTL)` and `EN (LTR)`.
   - Stress scene (`600` entities + active combat VFX + `3` factions) confirms Draw Calls `<=220` (Mid profile).
3. `python3 -m py_compile tools/blender_glb_pipeline/*.py` succeeds cleanly (and runs Blender kitbash test if `blender` binary is available locally).

**Report exact VFX, Audio, i18n, and Draw-Call audit results, then STOP and wait for Milestone 10.**
