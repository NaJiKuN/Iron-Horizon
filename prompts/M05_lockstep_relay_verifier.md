# MILESTONE 05 (`P0`) — `10 Hz` Lockstep `IMatchTransport`, `relay_server_go/`, `HashCheckpoint` Reconnect & Isolated `verifier_cpp`

> **Wave 3 — Milestone `M05` (Runs AFTER `M09c`, proving full single-player game before multiplayer infrastructure)**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.2` Sections 1, 7, 8) and inspect `core_sim/serialization/` and `sim_bridge_gdext/` before editing.

## 1. Role & Goal
Build the complete hardened Lockstep multiplayer stack: unified 3-mode `IMatchTransport` (`LocalLoopback` / `LanDirect` / `WssRelay`), Go relay/matchmaking server (`relay_server_go/` with `WSS/TLS 1.3 TCP_NODELAY`, `2 MB` buffers, `32 KB` `SNAPSHOT_CHUNK`, **`HashCheckpoint`-verified tamper-proof reconnect**, Fail-Closed `//go:build dev_mock_attestation`), standalone C++20 `verifier_cpp/` invoked strictly as a **`RLIMIT_CPU/AS`-bounded Subprocess Pool (zero `cgo`)** with `NO_CONTEST` bug-safety, and local `docker-compose.yml` (`postgres:16-alpine` + `local_supabase_auth_shim.sql`).

## 2. Exact Scope & Files to Create
- `core_sim/include/iron_horizon/net/match_transport.hpp` & `sim_bridge_gdext/src/lockstep_session.hpp/.cpp`:
  - Unified 3-mode **`IMatchTransport`** interface (refactoring/wrapping `M03`'s offline local tick driver cleanly without breaking single-player/campaign flows):
    1. `LocalLoopbackTransport` — Zero-latency `20 Hz` offline ticks.
    2. `LanDirectTransport` — UDP LAN lobby broadcast discovery + direct `TCP_NODELAY` `10 Hz` Lockstep turns.
    3. `WssRelayTransport` — Connects via Godot `WebSocketPeer` configured with `inbound_buffer_size = 2097152` and `outbound_buffer_size = 2097152` (`2 MB`), `32,768`-byte (`32 KB`) `SNAPSHOT_CHUNK` reassembly, `(ProtocolVersion, SimBuildHash, RulesetHash, CanonicalMapHash, PresetId)` handshake, dynamic `delayChangeEffectiveTurnId` (`100–300ms`), `16 cmds/turn` cap, `<15s` Delta / `<=60s` Snapshot reconnect, `60s`/`2`-pause `Grief-Pause` cap, `Slow-Peer >10s` policy, and `5` Tactical Pings.
  - **Tamper-Proof `HashCheckpoint` Reconnect Flow**: Every `100` turns (`10s`), send `8`-byte `WorldHash` to relay; on Snapshot reconnect for checkpoint `T`, after `ReadLz4Snapshot`, assert `ComputeHashes().world == server_certified_checkpoint_hash[T]` before resuming (rejecting tampered `1v1` snapshots immediately!) and replay buffered turns `T..T_now` at `MaxCatchUpTicksPerFrame = 8`.
- `verifier_cpp/`:
  - `main.cpp` — Headless C++20 Linux CLI linking `core_sim/`. Reads a match verification manifest (ruleset, map, initial seed, `HashCheckpoint` log, turn command stream, reported diverging `SplitSubHashes`), replays deterministically, **stops immediately at the first diverging checkpoint turn** (anti-DoS!), and outputs structured JSON verdict: `CLIENT_A_DIVERGED`, `CLIENT_B_DIVERGED`, `BOTH_DIVERGED_NO_CONTEST` (bug dump), or `ALL_MATCH`.
- `relay_server_go/`:
  - `go.mod`, `cmd/relay/main.go`, `internal/room/`, `internal/protocol/`, `internal/attestation/`, `internal/verifier/`, `internal/db/`.
  - `internal/attestation/play_integrity.go` (default production build — **Fail-Closed**!) and `internal/attestation/dev_mock.go` strictly gated behind **`//go:build dev_mock_attestation`**.
  - `internal/verifier/subprocess_pool.go` — **Zero `cgo`!** Invokes `verifier_cpp` binary inside a bounded worker pool (`max_workers`, per-player rate limit `1/15m`, `RLIMIT_CPU` & `RLIMIT_AS` OS limits via `syscall`/`prlimit` + wall-clock context timeout).
  - `internal/room/` — Full `10 Hz` turn lockstep aggregator, `HashCheckpoint` consensus tracker, lowest-RTT snapshot donor election + retry failover, `32 KB` chunk forwarder, `Slow-Peer` / `Grief-Pause`, and `Supabase JWT` verification.
- `supabase/local_supabase_auth_shim.sql` — Minimal Postgres 16 shim creating `auth` schema, `auth.users`, `auth.uid()`, `authenticated`, and `service_role` roles for local testing.
- `docker-compose.yml` — Spins up `postgres:16-alpine` (auto-running `local_supabase_auth_shim.sql` + `supabase/migrations/*.sql`), `relay_server_go` (built with `verifier_cpp` binary packaged in container), ready for one-command local integration testing.

## 3. Strict Engineering Constraints
- **Zero `cgo`** in `relay_server_go/`.
- Standard `go build ./...` (WITHOUT `-tags dev_mock_attestation`) MUST fail-closed if Play Integrity credentials are missing or invalid—verify this explicitly with a Go unit test!
- All `CommandHeader` wire serialization must use explicit Little-Endian byte packing (`36` bytes + `uint32_t unit_ids[sel_count]`).

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `cmake --build build -j` builds `verifier_cpp` + `core_sim_tests` + `sim_bridge_gdext`; 3-part Zero-FP gate on `core_sim` and `ctest` pass `100%`.
2. `cd relay_server_go && go test -v ./...` AND `go test -tags dev_mock_attestation -v ./...` pass ALL tests:
   - `TestFailClosedWithoutDevTag`: Proves default build rejects mock tokens.
   - `TestTwoPeerLockstepAndChunkedSnapshotReconnect`: Simulates 2 peers over local `WSS`, disconnects Peer B for `25s`, transfers `32 KB`-chunked `LZ4` snapshot (`>200 KB`), verifies `HashCheckpoint[T]` match, catches up live turns, and asserts identical `SplitSubHashes`.
   - `TestTampered1v1SnapshotRejected`: Donor alters 1 byte of cash in snapshot -> reconnecting peer rejects it via `HashCheckpoint[T]` mismatch!
   - `TestVerifierSubprocessPoolArbitration`: Feeds a forged desync into `subprocess_pool` -> `verifier_cpp` detects diverging peer in `<1s` and stops at first diverging checkpoint; tests `BOTH_DIVERGED_NO_CONTEST` case; verifies `RLIMIT` enforcement and zero crash propagation to Go server.
3. **Live Client-to-Relay Loopback Test**: Start `relay_server_go` locally (with `-tags dev_mock_attestation`), connect two headless `godot_client` / `WssRelayTransport` instances (`2 MB` `WebSocketPeer` buffers), exchange real `LockstepCommandView` turns & `TacticalPingEvent`s over `200+` ticks, and verify identical `HashCheckpoint` & `SplitSubHashes` with `0` disconnects or desyncs.
4. If `docker` is locally installed: `docker compose config` validates cleanly (and optional `docker compose up -d` healthcheck passes).

**Report exact C++, Go, live client-relay loopback, and integration test outputs, commit `M05` cleanly, then STOP and wait for Milestone 10 (`M10a` / `M10b`).**
