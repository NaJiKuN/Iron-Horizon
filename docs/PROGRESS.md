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
