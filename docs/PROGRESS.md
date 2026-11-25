# IRON HORIZON: TACTICAL COMMAND — Implementation Progress

## Milestone 01 (`M01`) — Core Math, Terrain, Navigation, Snapshot & Wire Foundation
**Status:** COMPLETE & VERIFIED (All 11/11 tests, cross-compiler determinism, static/lint gates, and 600-entity Release perf budget passed)

---

### 1. Local Toolchain & Compiler Versions
- **OS / Arch:** Debian 12 (bookworm) `x86_64` (4 vCPU)
- **CMake:** `3.25.1` (Ninja generator)
- **Primary Compiler (Clang):** `Debian clang version 14.0.6`
- **Cross-Compiler Verification (GCC):** `g++ 12.3.0` (`Ubuntu 12.3.0-1ubuntu1~22.04.3`)
- **Static Analyzer / Linter:** `clang-tidy` (`Debian LLVM version 14.0.6`)
- **Python:** `Python 3.11.2`
- **Git:** `git version 2.39.5`
- **GoogleTest:** System `libgtest-dev` (`1.12.1`)
- **Vendored C Libraries:**
  - `third_party/lz4/` — official upstream **LZ4 v1.9.4** (`lz4.h`, `lz4.c`)
  - `third_party/xxhash/` — official upstream **xxHash v0.8.2** (`xxhash.h`, `xxhash.c`)

---

### 2. Exact Build, Test & Verification Commands
```bash
# 1. Preflight environment verification
./scripts/preflight_env.sh

# 2. Release CMake configure & build (Clang 14, -O3 -Wall -Wextra -Werror)
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_CXX_COMPILER=clang++ -DCMAKE_C_COMPILER=clang \
  -DCMAKE_EXPORT_COMPILE_COMMANDS=ON
cmake --build build -j

# 3. Full unit, fuzz, snapshot bit-identity & 600-entity benchmark suite
ctest --test-dir build --output-on-failure
./build/core_sim_tests --gtest_filter=NavSimDeterminismTest.SnapshotSaveReloadBitIdentity

# 4. Determinism & pure-integer schema gates
python3 tools/check_core_sim_determinism.py core_sim
python3 tools/validate_ruleset.py

# 5. clang-tidy over core_sim/ (HeaderFilterRegex scopes checks to core_sim/, excluding third_party/)
find core_sim/src -name '*.cpp' -print0 | xargs -0 clang-tidy -p build
```

---

### 3. Verified Golden `XXHash64` Hashes & 600-Entity Benchmark
Scenario: `128×128` tactical map with cliff choke passes, northern `240t` BFS dam flood breached at tick `500`, `600` active RVO navigating entities (`Infantry`, `Tracked`, `SoftAckermann`, `Hovercraft`; mass classes `1/2/4/8`; clearance tiers `1/2`) simulated for `2,000` ticks continuous vs `Lz4Snapshot` Save/Reload into a cold world at tick `1,000`:

| Metric | Clang 14.0.6 (`-O3`) | GCC 12.3.0 (`-O3`) | Budget / Gate |
| --- | --- | --- | --- |
| `GOLDEN_WORLD_HASH` | `0xc18709c2c6515baf` | `0xc18709c2c6515baf` | Bit-identical (Continuous == Save/Reload == Cross-Compiler) |
| `GOLDEN_ENTITIES_HASH` | `0x21554bd9411425ae` | `0x21554bd9411425ae` | Bit-identical |
| `GOLDEN_TERRAIN_HASH` | `0x23f12a39c12978c9` | `0x23f12a39c12978c9` | Bit-identical |
| `GOLDEN_PRNG_HASH` | `0x3f5468397721b54d` | `0x3f5468397721b54d` | Bit-identical |
| `BENCH_600_ENTITIES_MS_PER_TICK` | **`1.0693 ms/tick`** | **`1.1833 ms/tick`** | **`<= 1.2000 ms/tick`** |
| `LZ4_SNAPSHOT_BYTES` | `26,787 B` (`26.2 KB`) | `26,787 B` (`26.2 KB`) | Compressed lossless `Lz4Snapshot` |
| `ctest` Suite | `11 / 11 Passed` | `11 / 11 Passed` | `100%` pass, `0` warnings under `-Werror` |
| `clang-tidy` (`core_sim/`) | `0` errors / `0` warnings | — | Clean |
| `check_core_sim_determinism.py` | `24` files verified clean | — | Zero `float`/`double`/`<cmath>`/`unordered_*`/`TODO` |

---

### 4. M01 Directory Inventory
- **Build, Tooling & CI**
  - `CMakeLists.txt`
  - `.clang-tidy`
  - `.github/workflows/ci.yml`
  - `scripts/preflight_env.sh`
  - `tools/check_core_sim_determinism.py`
  - `tools/validate_ruleset.py`
  - `docs/SPEC.md`
  - `docs/PROGRESS.md`
  - `prompts/M01_core_math_terrain_nav.md`
- **Vendored Third-Party (`third_party/`)**
  - `third_party/lz4/lz4.h`, `third_party/lz4/lz4.c`
  - `third_party/xxhash/xxhash.h`, `third_party/xxhash/xxhash.c`
- **Deterministic Simulation Library (`core_sim/`)**
  - Math: `fixed64.hpp` (`__int128` fast path + 64-bit split-limb portable path + CLZ/Newton `Sqrt`), `xoshiro256ss.hpp`, `lut_trig.hpp` / `lut_trig.cpp` (`4096`-entry `Sin/Cos` + octant `Atan2`)
  - Data: `pure_int_json.hpp` / `pure_int_json.cpp`
  - Terrain & Navigation: `tile_packed.hpp` (`4B` exact bit-layout), `terrain_grid.hpp` / `terrain_grid.cpp` (`16×16` chunks, clearance, dual-layer bridges, `240t` BFS dam flood via 4-byte `dam_breached_tick`), `chunked_hpa.hpp` / `chunked_hpa.cpp`, `lazy_flow_field.hpp` / `lazy_flow_field.cpp` (stateless cache strictly keyed by `(DestinationTile, PassabilityMask, ClearanceTier, ChunkTerrainVersion)`), `rvo_nonholonomic.hpp` / `rvo_nonholonomic.cpp` (2-stage mass-weighted `1/2/4/8` ORCA + non-holonomic `Infantry`/`Tracked`/`SoftAckermann`/`SoftHydrodynamic`/`Hovercraft` + `20t` stuck-nudge recovery)
  - Serialization & World ABI: `lockstep_wire.hpp` / `lockstep_wire.cpp` (`36B CommandHeader` + `LockstepCommandView`, `28` opcodes, `sel_count <= 200`), `split_sub_hasher.hpp` / `split_sub_hasher.cpp`, `lz4_snapshot.hpp` / `lz4_snapshot.cpp`, `sim_world_abi.hpp`, `nav_sim_world.hpp` / `nav_sim_world.cpp`
- **Test Suite (`core_sim_tests/`)**
  - `test_fixed64_and_trig.cpp` (`150,000+` fast vs portable `Mul`/`Div` + `10,000+` `Sqrt` bit-identity & LUT trig accuracy)
  - `test_pure_int_json.cpp` (rejects floats, scientific notation, duplicate keys; validates nested pure-int trees)
  - `test_terrain_bridge_dam.cpp` (4B packing, dual-layer bridge intact/destroyed, `240t` BFS flood wave + 4B `dam_breached_tick` reconstruction)
  - `test_hpa_and_flow_field.cpp` (cross-domain `LazyFlowField` isolation, warm vs cold bit-identity, `ChunkedHpaStar` bridge & clearance routing)
  - `test_rvo_and_snapshot.cpp` (mass-weighted RVO, Tracked 55% reverse, `20t` stuck-nudge, `2,000`-tick continuous vs tick-`1,000` `Lz4Snapshot` save/reload + `600`-entity benchmark)
  - `test_lockstep_wire.cpp` (`36B` header size, all `28` opcodes, `sel_count == 200` / `> 200` rejection, framing & truncation bounds)

---

### 5. Local Environment Notes for `M02`
- `M02` (`core_sim` combat, economy, sensors, fog-of-war, 3-faction starter slice, `data/` pure-integer JSON rulesets) has **all required tools pre-installed** (`cmake 3.25.1`, `clang++ 14.0.6`, `g++ 12.3.0`, `clang-tidy 14.0.6`, `ninja`, `libgtest-dev`, `python3`, `python3-yaml`).
- `tools/validate_ruleset.py` is already wired into CMake/CI and will automatically validate all `data/**/*.json` files once `M02` creates the `data/` ruleset directory.
- Optional tools for later milestones (`M03+` Godot 4.4.1, `M04+` Android NDK, `M05+` Go / Docker) are not installed in this container and will be addressed when those milestones start.
- Existing Android Studio container template files (`app/`, `gradle/`, `build.gradle.kts`, `settings.gradle.kts`, `metadata.json`) remain untouched and intact for `M04`.

---

## Milestone 02 (`M02`) — Core Combat, Economy, Sensors, Traits, Visibility Gate & Render Bridge
**Status:** COMPLETE & VERIFIED (All 20/20 tests — 11 M01 + 9 M02 — cross-compiler Clang/GCC determinism, zero-alloc render extraction, `clang-tidy`, determinism & pure-integer schema gates, and 600-entity `SimWorld` Release perf budget passed)

---

### 1. Exact Build, Test & Verification Commands
```bash
# 1. Preflight environment verification
./scripts/preflight_env.sh

# 2. Release CMake configure & build (Clang 14.0.6, -O3 -Wall -Wextra -Werror)
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_CXX_COMPILER=clang++ -DCMAKE_C_COMPILER=clang \
  -DCMAKE_EXPORT_COMPILE_COMMANDS=ON
cmake --build build -j

# 3. Full M01 + M02 test suite (20/20 tests)
ctest --test-dir build --output-on-failure

# 4. Golden 2,000-tick combat save/reload & 600-entity SimWorld benchmark
./build/core_sim_tests --gtest_filter=M02EconomyAndBattle.FullCombatSaveReload2000Ticks

# 5. Pure-integer ruleset & determinism static gates
python3 tools/validate_ruleset.py data/
python3 tools/check_core_sim_determinism.py core_sim

# 6. clang-tidy over all core_sim/src/*.cpp (0 warnings / 0 errors)
find core_sim/src -name '*.cpp' -print0 | xargs -0 -n1 -P4 clang-tidy -p build --quiet

# 7. Cross-compiler GCC 12.3.0 verification
cmake -S . -B build-gcc -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++
cmake --build build-gcc -j
ctest --test-dir build-gcc --output-on-failure
rm -rf build-gcc
```

---

### 2. Verified Golden `XXHash64` Hashes & 600-Entity `SimWorld` Benchmark
Scenario: Live `ATC` vs `VID` vertical-slice combat (`2,000` ticks continuous vs `Lz4Snapshot` Save/Reload into a cold `SimWorld` at tick `1,000`) plus `600` active `SimWorld` entities benchmark:

| Metric | Clang 14.0.6 (`-O3`) | GCC 12.3.0 (`-O3`) | Budget / Gate |
| --- | --- | --- | --- |
| `M02_GOLDEN_WORLD_HASH` | `0x1a0bff4899d6382e` | `0x1a0bff4899d6382e` | Bit-identical (Continuous == Save/Reload == Cross-Compiler) |
| `M02_GOLDEN_ENTITIES_HASH` | `0xcf10d9d72ed5cd6e` | `0xcf10d9d72ed5cd6e` | Bit-identical |
| `M02_GOLDEN_ECONOMY_HASH` | `0x676f1d4b25b133b4` | `0x676f1d4b25b133b4` | Bit-identical |
| `M02_GOLDEN_PROJECTILES_HASH` | `0x5af673e95b6d6414` | `0x5af673e95b6d6414` | Bit-identical |
| `M02_GOLDEN_SENSORS_HASH` | `0x16f70927a3b1d061` | `0x16f70927a3b1d061` | Bit-identical |
| `M02_LZ4_SNAPSHOT_BYTES` | `5,882 B` | `5,882 B` | Bit-identical lossless `Lz4Snapshot` |
| `M02_BENCH_600_MS_PER_TICK` | **`0.6296 ms/tick`** | **`0.7140 ms/tick`** | **`<= 1.2000 ms/tick`** |
| `ExtractRenderState` Heap Allocs | `0` allocs / `100` calls | `0` allocs / `100` calls | Strict zero heap allocation |
| `M01_GOLDEN_WORLD_HASH` (Regression) | `0xc18709c2c6515baf` | `0xc18709c2c6515baf` | Intact & bit-identical |
| `ctest` Suite | `20 / 20 Passed` | `20 / 20 Passed` | `100%` pass, `0` warnings under `-Werror` |
| `clang-tidy` (`core_sim/src/`) | `0` errors / `0` warnings | — | Clean across all 20 `.cpp` units |
| `validate_ruleset.py data/` | `2 / 2` JSON files clean | — | Strict pure-integer schema |
| `check_core_sim_determinism.py` | `47` files verified clean | — | Zero `float`/`double`/`<cmath>`/`unordered_*`/`TODO` |

---

### 3. M02 File Inventory
- **Prompt & Pure-Integer Ruleset Data (`data/`)**
  - `prompts/M02_core_combat_economy_sensors.md`
  - `data/balance_matrix.json` (canonical 5×7 damage multipliers, clamped `[3000, 15000]`, cover & friendly-fire rules)
  - `data/factions/vertical_slice_mini.json` (3 factions `ATC`, `VID`, `VSK` with `extends` prototype inheritance, sub-commander bounds, and 3-pillar counter floor)
- **Deterministic Simulation Library (`core_sim/`)**
  - Traits & Data:
    - `core_sim/include/iron_horizon/traits/trait_registry.hpp`, `core_sim/src/traits/trait_registry.cpp`
    - `core_sim/include/iron_horizon/data/balance_matrix.hpp`, `core_sim/src/data/balance_matrix.cpp`
    - `core_sim/include/iron_horizon/data/faction_registry.hpp`, `core_sim/src/data/faction_registry.cpp`
  - World, ECS & Economy:
    - `core_sim/include/iron_horizon/world/sparse_set.hpp`
    - `core_sim/include/iron_horizon/world/entity.hpp`
    - `core_sim/include/iron_horizon/world/economy_production.hpp`, `core_sim/src/world/economy_production.cpp` (2-tier power `50%–99%` / `<50%` + blackout infiltration, harvester cycles, scaffold/drone construction, tunnel network)
    - `core_sim/include/iron_horizon/world/sim_world.hpp`, `core_sim/src/world/sim_world.cpp` (unified tick loop, `Lz4Snapshot`, `SplitSubHashes`, zero-alloc `ExtractRenderState`)
  - Sensors, Combat & Airfield FSM:
    - `core_sim/include/iron_horizon/combat/sensor_grid_4hz.hpp`, `core_sim/src/combat/sensor_grid_4hz.cpp` (4Hz LOS, stealth reveal rules, radar blips, `GlobalTerrainVersion`-keyed occluder cache)
    - `core_sim/include/iron_horizon/combat/per_player_ghost_map.hpp`, `core_sim/src/combat/per_player_ghost_map.cpp`
    - `core_sim/include/iron_horizon/combat/airfield_fsm.hpp`, `core_sim/src/combat/airfield_fsm.cpp` (airfield slots, Auto-RTB, `OrphanLoiter` rebind, altitude-gated CIWS vs SAM AA)
    - `core_sim/include/iron_horizon/combat/ballistics_384.hpp`, `core_sim/src/combat/ballistics_384.cpp` (384-slot deterministic projectile ring, hitscan/ballistic/guided/AoE + cover/friendly-fire)
  - Visibility Gate & Zero-Alloc Render Bridge:
    - `core_sim/include/iron_horizon/serialization/visibility_command_gate.hpp`, `core_sim/src/serialization/visibility_command_gate.cpp`
    - `core_sim/include/iron_horizon/serialization/render_state_view.hpp` (`POD` double-buffered `RenderStateView` contract)
- **M02 Test Suite (`core_sim_tests/`)**
  - `core_sim_tests/m02_test_helpers.hpp`
  - `core_sim_tests/test_m02_registry_and_balance.cpp`
  - `core_sim_tests/test_m02_visibility_and_render.cpp`
  - `core_sim_tests/test_m02_power_stealth_airfield.cpp`
  - `core_sim_tests/test_m02_economy_and_battle.cpp`

---

### 4. Local Environment Notes for `M03`
- `core_sim` (`libcore_sim.a`) exposes a zero-allocation `ExtractRenderState(player_id, RenderStateView&)` bridge and `SimWorld` lockstep command ingestion ready for GDExtension wrapping in `M03`.
- No Godot/GDExtension code was introduced in `M02` (strict anti-bleed); `M03` will probe/configure Godot 4.4.1 / `godot-cpp` separately.

