# MILESTONE 01 (`P0`) — `core_sim/` Math, Determinism Harness, Terrain & Navigation

> **Read First**: Read `docs/SPEC.md` completely before writing any file. All invariants, ABI contracts, and schemas in `docs/SPEC.md` are normative.

## 1. Role & Goal
Act as a **Principal C++20 Deterministic RTS Systems Architect**. Establish the repository build system, CI determinism gates, `scripts/preflight_env.sh`, vendored `lz4`/`xxhash`, `Fixed64` + `LutTrig/Atan2`, `PureIntJson`, `TilePacked4B` terrain grid (bridges & dam BFS flood), `ChunkedHpaStar` + stateless `LazyFlowField` + 2-stage non-holonomic `RVO`, `Lz4Snapshot`, and `SplitSubHashes`.

## 2. Exact Scope & Files to Create
- `scripts/preflight_env.sh` — Checks local `cmake`, `clang++`/`g++`, `clang-tidy`, `python3`, `godot` (Desktop), and reports optional availability of `ANDROID_NDK_HOME` (`r28b+`), `gradle`, `go`, `docker` without failing Desktop-only builds.
- `CMakeLists.txt` & `.clang-tidy` — C++20 `-Wall -Wextra -Werror`, builds `core_sim` (static lib) and `core_sim_tests` (GoogleTest via `FetchContent` or system package). Configure `.clang-tidy` with `HeaderFilterRegex: 'core_sim/(include|src)/.*'` excluding `third_party/`, banning `float`, `double`, `<cmath>`, `std::unordered_map`, `std::unordered_set`, `std::rand`, `std::chrono`.
- `.github/workflows/ci.yml` — Runs `clang-tidy -Werror` on `core_sim/`, `tools/validate_ruleset.py`, and `ctest` on both `x86_64` and `arm64` (via QEMU/cross-compile or native runner), asserting identical golden `XXHash64` hashes.
- `third_party/lz4/` & `third_party/xxhash/` — Minimal audited C implementations (`lz4.h/.c`, `xxhash.h`) cleanly integrated into `CMakeLists.txt`.
- `core_sim/include/iron_horizon/math/`:
  - `fixed64.hpp` — Exact saturated `Mul` (`unsigned __int128` fast path + portable 64-bit split-limb fallback, **both compiled & fuzz-tested bit-identical**), saturated `Div`, CLZ-accelerated `Sqrt`, `FromMeters/FromCm/FromBps`.
  - `lut_trig.hpp` — `4096`-entry fixed-point `Sin`/`Cos` LUT + octant-reduced `Atan2(dy, dx)` LUT (`int16_t` centidegrees / `Fixed64` radians) with zero floats.
  - `xoshiro256ss.hpp` — Deterministic PRNG with explicit state serialization.
- `core_sim/include/iron_horizon/data/pure_int_json.hpp` & `.cpp` + `tools/validate_ruleset.py` — Strict integer-only JSON parser (objects, arrays, strings, `int64_t`, bools; **rejects any floating-point or scientific-notation token**).
- `core_sim/include/iron_horizon/pathfinding/`:
  - `tile_packed.hpp` — Exact `TilePacked4B` (`static_assert(sizeof(TilePacked4B) == 4)`) shared with Godot terrain.
  - `terrain_grid.hpp/.cpp` — `16×16` chunks (`128×128`, `192×192`, `256×256`), `Elevation Tiers 0..3`, `4` passability masks (`Ground, Naval, Amphibious, Buildable`), `Clearance (1/2)`, synchronous `O(footprint)` updates, `ChunkTerrainVersion`, dual-layer Bridges (`Deck` vs `Water`, intact/destroyed toggle), and `BFS` Dam Flood Basin wave (`1` chunk / `15t` over `240t`, converting basin to `Shallow_Amphibious`).
  - `chunked_hpa.hpp/.cpp` & `lazy_flow_field.hpp/.cpp` — Stateless deterministic flow-field keyed strictly by **`(DestinationTile, PassabilityMask, ClearanceTier, ChunkTerrainVersion)`** (zero cross-domain contamination; zero history state).
  - `rvo_nonholonomic.hpp/.cpp` — Stage 1 static-obstacle projection + mass-weighted `RVO (1/2/4/8)` -> Stage 2 non-holonomic controller (`Tracked` pivot/`55%` reverse, `Soft-Ackermann`, `Soft-Hydrodynamic` ship bow-thruster, `Hovercraft` drift) + `20t` stuck-nudge recovery.
- `core_sim/include/iron_horizon/serialization/`:
  - `lz4_snapshot.hpp/.cpp` & `split_sub_hasher.hpp/.cpp` (`XXHash64` across `world, entities, economy, projectiles, sensors, prng, terrain`).
  - `lockstep_wire.hpp/.cpp` — Canonical `36`-byte `CommandHeader` + `LockstepCommandView` (`sel_count <= 200`, `28` `CommandOpcode`s) Little-Endian serializer/deserializer.
- `core_sim_tests/` — Comprehensive `GoogleTest` suite.

## 3. Strict Engineering Constraints
- **Zero Godot headers**, zero `float`/`double`, zero `std::unordered_*`, zero `// TODO` or stub functions.
- Every unit test must compile cleanly with zero warnings under `-Werror`.
- Do NOT implement combat, factions, Godot, or networking yet—keep M01 laser-focused on rock-solid deterministic foundation.

## 4. Mandatory Automated Acceptance Gate (Run Before Stopping)
1. `./scripts/preflight_env.sh` exits `0`.
2. `cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build -j` succeeds cleanly (`0` warnings).
3. `clang-tidy` check over `core_sim/` passes with `0` errors.
4. `ctest --test-dir build --output-on-failure` passes ALL tests:
   - `Fixed64FastVsPortableBitIdentity`: 100,000+ randomized + boundary (`INT64_MIN`, `INT64_MAX`, overflow, `0`, negative fractions) pairs proving `Mul`/`Div` `__int128` == portable 64-bit limbs bit-for-bit, plus `Sqrt` & `Atan2` accuracy.
   - `PureIntJsonRejectsFloats`: rejects `"1.5"`, `"1e3"`, accepts nested integer schemas.
   - `LazyFlowFieldDomainIsolation`: Ships, Infantry, `Clearance 1` tanks, and `Clearance 2` Colossi targeting the exact same tile never contaminate each other's cached flow-fields; warm cache == cold rebuilt cache bit-for-bit.
   - `TerrainBridgeAndDamFloodDeterminism`: Bridge destruction updates deck passability while keeping water passable; Dam breach propagates `BFS` flood deterministically over `240t` and serializes in `4` bytes (`dam_breached_tick`).
   - `SnapshotSaveReloadBitIdentity`: Simulate `2,000` ticks of `600` moving RVO entities continuously vs save/reload `Lz4Snapshot` at tick `1,000` -> assert exact `SplitSubHashes` match AND average tick time `<= 1.2 ms`.
   - `WireCommandRoundTrip`: Serialize/deserialize all `28` opcodes including `DrawFormation` (2 endpoints) and `sel_count = 200`.

**Report exact build/test outputs and timing metrics, then STOP and wait for Milestone 02.**
