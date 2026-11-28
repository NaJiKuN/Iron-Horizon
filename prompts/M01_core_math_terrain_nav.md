# MILESTONE 01 (`P0`) — `core_sim/` Math, Determinism Harness, Terrain & Navigation

> **Wave 1 — Sub-Sessions `M01a` & `M01b`**  
> **Read First**: Read [AGENTS.md](../AGENTS.md) and [docs/SPEC.md](../docs/SPEC.md) (`v4.2`) completely before writing any file. All invariants, ABI contracts, and schemas in `docs/SPEC.md` are normative.

## Sub-Session Split (`git commit` after each passing sub-session)
- **`M01a` (`CMake` + `preflight_env.sh` + 3-Part Zero-FP Gate + `Fixed64/Trig` + `PureIntJson` + `lz4/xxhash` + `LockstepWire`)**: Set up build targets (isolating `core_sim_third_party` for `lz4`/`xxhash` from `core_sim`), `tools/check_determinism_ast.py`, `-mgeneral-regs-only` + `objdump` zero-FP check, scoped `.clang-tidy`, `.github/workflows/ci.yml`, `fixed64.hpp`, `lut_trig.hpp`, `xoshiro256ss.hpp`, `pure_int_json.hpp/.cpp`, `tools/validate_ruleset.py`, `lockstep_wire.hpp/.cpp`, and unit tests (`Fixed64FastVsPortableBitIdentity`, `PureIntJsonRejectsFloats`, `WireCommandRoundTrip`).
- **`M01b` (`TilePacked4B` + `TerrainGrid` + `ChunkedHpaStar` + `LazyFlowField` + `RVO` + `Lz4Snapshot`)**: Implement `tile_packed.hpp`, `terrain_grid.hpp/.cpp` (bridges & dam BFS flood), `chunked_hpa.hpp/.cpp`, `lazy_flow_field.hpp/.cpp`, `rvo_nonholonomic.hpp/.cpp`, `lz4_snapshot.hpp/.cpp`, `split_sub_hasher.hpp/.cpp`, and unit tests (`LazyFlowFieldDomainIsolation`, `TerrainBridgeAndDamFloodDeterminism`, `SnapshotSaveReloadBitIdentity` at `600` entities with `<= 3.0 ms` CI / `<= 1.2 ms` local and `0` heap allocations during `StepTick`).

---

## 1. Role & Goal
Act as a **Principal C++20 Deterministic RTS Systems Architect**. Establish the repository build system, the **3-part Zero-FP CI determinism gate**, `scripts/preflight_env.sh`, vendored `lz4`/`xxhash`, `Fixed64` + `LutTrig/Atan2`, `PureIntJson`, `TilePacked4B` terrain grid (bridges & dam BFS flood), `ChunkedHpaStar` + stateless `LazyFlowField` + 2-stage non-holonomic `RVO`, `Lz4Snapshot`, and `SplitSubHashes`.

## 2. Exact Scope & Files to Create
- `scripts/preflight_env.sh` — Checks local `cmake`, `clang++`/`g++`, `objdump`/`llvm-objdump`, `clang-tidy`, `python3`, `godot` (Desktop), and reports optional availability of `ANDROID_NDK_HOME` (`r28b+`), `gradle`, `go`, `docker` without failing Desktop-only builds.
- `tools/check_determinism_ast.py` — Automated Python/Clang AST & token determinism gate scanning `core_sim/(include|src)/` (excluding `third_party/`, stripping C/C++ comments and string literals so comments never false-positive) and failing non-zero on ANY `float`, `double`, `long double`, floating-point literal (`1.5`, `1.0f`, `1e3`), `<cmath>`, `std::unordered_map`, `std::unordered_set`, `std::rand`, `std::chrono`, or pointer-address sorting.
- `CMakeLists.txt` & `.clang-tidy` — C++20 `-Wall -Wextra -Werror` (pinning `CMAKE_ARCHIVE_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}` so `build/libcore_sim.a` has a stable CI path):
  - Compile vendored `third_party/{lz4,xxhash}` (`lz4.c`, `xxhash.c`) in an isolated static library target **`core_sim_third_party`** (WITHOUT `-mgeneral-regs-only` so vendor SIMD/SSE helpers never fail compilation; `core_sim` links against `core_sim_third_party` and includes non-inlined `xxhash.h` declarations WITHOUT `XXH_INLINE_ALL`).
  - Compile **`core_sim`** (static lib linking `core_sim_third_party`) with **`target_compile_options(core_sim PRIVATE $<$<CXX_COMPILER_ID:GNU,Clang,AppleClang>:-mgeneral-regs-only>)`** (`PRIVATE` is mandatory so downstream `core_sim_tests`/GoogleTest and `sim_bridge_gdext`/`godot-cpp` targets can still use floats!) on `x86_64` & `arm64` to hard-ban floating-point instructions at compile time.
  - Build `core_sim_tests` (GoogleTest via `FetchContent` or system package).
  - Configure `.clang-tidy` (`HeaderFilterRegex: 'core_sim/(include|src)/.*'`, excluding `third_party/`) with `-Werror` for bugprone/concurrency/type checks.
- `.github/workflows/ci.yml` — Runs the full **3-part Zero-FP Gate** (`python3 tools/check_determinism_ast.py core_sim/`, `objdump`/`llvm-objdump` verification proving `0` floating-point instructions — `x86_64` x87/SSE/AVX and `arm64` FP/NEON — in `build/libcore_sim.a`, and `clang-tidy -Werror` on `core_sim/`), `tools/validate_ruleset.py` (`--self-test` in `M01a`, plus `data/` whenever populated), and `ctest` on both `x86_64` and `arm64` (via QEMU/cross-compile or native runner), asserting identical golden `XXHash64` hashes.
- `third_party/lz4/` & `third_party/xxhash/` — Minimal audited C implementations (`lz4.h/.c`, `xxhash.h/.c`) cleanly integrated into `core_sim_third_party`.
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
2. `cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build -j` succeeds cleanly (`0` warnings) with `-mgeneral-regs-only` active on `core_sim`.
3. **3-Part Zero-FP Gate** passes `100%`:
   - `python3 tools/check_determinism_ast.py core_sim/` exits `0` (and verify a negative self-test rejects `float`/`std::unordered_map`).
   - `objdump -d build/libcore_sim.a` (or `llvm-objdump -d`) verifies `> 0` disassembled instructions and **`0` floating-point instructions** (`x86_64` x87/SSE/AVX and `arm64` FP/NEON) across all object files in `libcore_sim.a`.
   - `clang-tidy` check over `core_sim/` passes with `0` errors.
4. `ctest --test-dir build --output-on-failure` passes ALL tests:
   - `Fixed64FastVsPortableBitIdentity`: 100,000+ randomized + boundary (`INT64_MIN`, `INT64_MAX`, overflow, `0`, negative fractions) pairs proving `Mul`/`Div` `__int128` == portable 64-bit limbs bit-for-bit, plus `Sqrt` & `Atan2` accuracy.
   - `PureIntJsonRejectsFloats`: rejects `"1.5"`, `"1e3"`, accepts nested integer schemas.
   - `LazyFlowFieldDomainIsolation`: Ships, Infantry, `Clearance 1` tanks, and `Clearance 2` Colossi targeting the exact same tile never contaminate each other's cached flow-fields; warm cache == cold rebuilt cache bit-for-bit.
   - `TerrainBridgeAndDamFloodDeterminism`: Bridge destruction updates deck passability while keeping water passable; Dam breach propagates `BFS` flood deterministically over `240t` and serializes in `4` bytes (`dam_breached_tick`).
   - `SnapshotSaveReloadBitIdentity`: Simulate `2,000` ticks of `600` moving RVO entities continuously vs save/reload `Lz4Snapshot` at tick `1,000` -> assert exact `SplitSubHashes` match AND average tick time **`<= 3.0 ms` in CI (`<= 1.2 ms` on local reference benchmark) AND `0` heap allocations during `StepTick`**.
   - `WireCommandRoundTrip`: Serialize/deserialize all `28` opcodes including `DrawFormation` (2 endpoints) and `sel_count = 200`.

**Report exact build/test outputs, Zero-FP audit results, and timing metrics, commit `M01a` / `M01b` cleanly, then STOP and wait for Milestone 02 (`M02a`).**
