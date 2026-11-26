# MILESTONE 10 (`P1/P2`) — `Supabase` Live-Ops, Store Compliance, Touch Map Editor, Versioned Replays & Final PAD Release Gate

> **Read First**: Read `docs/SPEC.md` completely (Sections 0–9) and inspect `relay_server_go/`, `supabase/`, `godot_client/`, and `scripts/` before editing.

## 1. Role & Goal
Complete production readiness across Backend/Compliance, Replays, Offline Auto-Save, Touch Map Editor, and final release verification: `supabase/migrations/*.sql` (verified locally on `postgres:16-alpine` + `local_supabase_auth_shim.sql`!), server-only ELO & Dodge penalties, **In-App + Web Account Deletion**, **UGC Map Report/Auto-Quarantine**, **Google Play Data Safety** docs, `60s` **`"Play Unranked vs Adaptive AI"`** cold-queue UX, Touch Map Editor (`20`-step `Delta Commands`), `10`-slot versioned Replays (`Ruleset` archives + header summary fallback), atomic offline auto-save, `Single-Bind` `profile.json`, and the final end-to-end release gate!

## 2. Exact Scope & Files to Create
- `supabase/migrations/`:
  - `001_profiles_and_elo.sql` — `player_profiles`, `ranked_matches`, `elo_history`, `dodge_penalties`, strict **RLS** policies allowing `authenticated` users read-only access to ELO/match tables while granting write privileges **exclusively to `service_role`** (used by `relay_server_go`).
  - `002_ugc_maps_and_moderation.sql` — `ugc_maps`, `ugc_map_reports`, trigger-based **Auto-Quarantine** when unique reporter count crosses threshold (`>=3`), blocking quarantined maps from matchmaking/downloads.
  - `003_account_deletion_rpc.sql` — `request_account_deletion()` RPC scrubbing PII, anonymizing match history, removing UGC ownership, and supporting both **In-App** and **Web Account Deletion** (`docs/compliance/web_account_deletion_spec.md` & `docs/compliance/google_play_data_safety.md`).
- `relay_server_go/internal/db/` & `internal/matchmaking/`:
  - Postgres integration writing Ranked ELO updates, `verifier_cpp` `PENDING_VERIFY` verdicts (`Ranked Loss` vs `NO_CONTEST`), Dodge penalties, UGC map download/quarantine checks, and `60s` cold-queue state signaling (`0` hidden bots in Ranked!).
- `godot_client/`:
  - **Lobby & Cold-Queue UX** (`scripts/lobby_matchmaking.gd`) — Ranked / Custom / LAN / Skirmish lobbies, `Single-Bind` `profile.json` persistence, **In-App Account Deletion** settings flow, UGC Map Report button, and explicit **`"Play Unranked vs Adaptive AI"`** offer after `60s` in Ranked queue.
  - **Touch Map Editor** (`scenes/map_editor.tscn`, `scripts/map_editor_controller.gd`) — Edits `TilePacked4B` grids directly (Elevation, Biomes, Water, Bridges, Dams, 3-Ring Supply Nodes, Spawn Presets), **`20`-step `Delta Commands` Undo/Redo**, live Symmetry + `BFS` Fairness overlay (`<=2t` / `<=5%`), **`1-Tap Playtest`**, and `<=256 KB` `LZ4` export with `Canonical MapHash`.
  - **Versioned Replays (`10` Slots) & Atomic Offline Auto-Save** (`scripts/replay_and_save_manager.gd`) — Archives prior `Ruleset` JSON bundles (`~40 KB`/patch) inside replay package; if `SimBuildHash` differs on a future patch, cleanly falls back to **`Summary + Timeline` header inspection**; atomic temp-file + rename offline campaign/skirmish auto-save (`Lz4Snapshot`).
- `scripts/release_audit.sh` — Master end-to-end verification script running every checklist gate across `core_sim`, `sim_bridge_gdext`, `verifier_cpp`, `relay_server_go`, `supabase/migrations`, `godot_client`, and Android/PAD checks.

## 3. Strict Engineering Constraints
- **Zero client write access to ELO/Ranked tables** — prove via Postgres RLS test running as `SET ROLE authenticated` expecting `ERROR: permission denied` / RLS violation!
- **Zero hidden bots in Ranked** — `60s` fallback must explicitly label and route to **Unranked vs Adaptive AI**.
- **Zero `// TODO`, `FIXME`, or stubbed methods** anywhere in the repository (`grep` check enforced in `release_audit.sh`).

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. Run `./scripts/release_audit.sh` and confirm ALL local gates pass `100%`:
   - `clang-tidy -Werror` on `core_sim/` (`0` floats, `0` unordered containers).
   - Full `ctest` suite (`Fixed64` fast==portable, `Save/Reload`, `Zero-Heap ExtractRenderState`, `Signature Mechanics`, `Official Maps BFS`, `Tier 1 [40%, 60%]` & `Tier 2 [38%, 62%]` AI Balance, `7` Scenarios).
   - `relay_server_go` tests (`default Fail-Closed` AND `-tags dev_mock_attestation`, `HashCheckpoint` reconnect, `verifier_cpp` subprocess pool).
   - If `docker` is locally installed: `docker compose up -d postgres` -> run SQL RLS + Auto-Quarantine + `request_account_deletion()` integration test script (`tests/test_supabase_rls.sh`) proving `authenticated` cannot tamper with ELO and `service_role` succeeds!
   - Godot headless suite verifying Touch Map Editor `20`-step Undo/Redo + `1-Tap Playtest`, `10`-slot Replay record/playback + mismatched `SimBuildHash` fallback, atomic offline auto-save reload, and `0` errors.
   - Zero `TODO`/`FIXME`/`STUB` scan across `core_sim/`, `sim_bridge_gdext/`, `verifier_cpp/`, `godot_client/scripts/`, `relay_server_go/`, `android_plugin_kotlin/`, `supabase/`.
   - If Android NDK/Gradle/bundletool are installed locally: run `scripts/verify_android_artifacts.sh` verifying `16KB` ELF (`>=0x4000`), `targetSdk 36`, `appCategory="game"`, `Base <= 160 MB`, total PAD `<= 1,400 MB`.

**Produce the final Release Audit Report summarizing every passed gate (and any CI-only Android/Docker gates if tools were absent locally).**
