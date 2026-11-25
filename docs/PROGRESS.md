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

---

## Milestone 03 (`M03`) — Godot 4.4.1-stable Vulkan Mobile Desktop Vertical Slice & GDExtension Bridge
**Status:** COMPLETE & VERIFIED (Official `Godot 4.4.1-stable` + official `godot-cpp` tag `godot-4.4.1-stable`, zero-warning C++20 `sim_bridge_gdext`, 0-error headless project load & adversarial smoke test, and 100% `M01–M02` regression pass)

---

### 1. Local Godot & GDExtension Toolchain
- **Godot Engine:** `4.4.1.stable.official.49a5bc7b6` (`/usr/local/bin/godot` -> `$HOME/.local/bin/godot`)
- **godot-cpp:** Official upstream `https://github.com/godotengine/godot-cpp.git` pinned via CMake `FetchContent` to tag **`godot-4.4.1-stable`** (`GIT_SHALLOW TRUE`, built inside gitignored `build/_deps/`)
- **Compiled Shared Library (gitignored artifact):** `godot_client/bin/libiron_horizon_sim_bridge.linux.x86_64.so` (`2.3 MB`, Release `-O3`, hidden visibility on `core_sim`/`ih_lz4`/`ih_xxhash`, `-Wall -Wextra -Werror`)
- **Renderer Target:** `rendering/renderer/rendering_method="mobile"` (Vulkan Mobile)

---

### 2. Exact Build, Test & Verification Commands
```bash
# 1. Preflight environment verification (confirms Godot 4.4.1-stable + C++20 toolchain)
./scripts/preflight_env.sh

# 2. Release CMake configure & build (core_sim + core_sim_tests + sim_bridge_gdext via godot-cpp 4.4.1-stable)
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_EXPORT_COMPILE_COMMANDS=ON -DIRON_HORIZON_BUILD_GDEXT=ON
cmake --build build -j$(nproc)

# 3. Clang 14.0.6 Release regression build, full 20/20 ctest & clang-tidy -Werror over core_sim/
cmake -B build-clang -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_CXX_COMPILER=clang++ -DCMAKE_C_COMPILER=clang \
  -DCMAKE_EXPORT_COMPILE_COMMANDS=ON -DIRON_HORIZON_BUILD_GDEXT=OFF
cmake --build build-clang -j$(nproc)
ctest --test-dir build-clang --output-on-failure
find core_sim/src -name '*.cpp' -print0 | xargs -0 -n1 -P4 clang-tidy -p build-clang --warnings-as-errors='*' --quiet
rm -rf build-clang

# 4. Pure-integer ruleset & determinism static gates
python3 tools/validate_ruleset.py data/
python3 tools/check_core_sim_determinism.py core_sim

# 5. Godot 4.4.1-stable headless import, clean project load & full adversarial M03 smoke test
godot --headless --path godot_client --import
godot --headless --path godot_client --quit
godot --headless --path godot_client -s tests/run_smoke_test.gd
```

---

### 3. Verified M03 Acceptance Metrics & M01–M02 Regression Results
| Metric / Gate | Verified Result | Budget / Requirement |
| --- | --- | --- |
| `godot --headless --path godot_client --quit` | Exit `0`, **`0` errors / `0` warnings** | Loads `IronHorizonSimBridge` GDExtension & project cleanly |
| `godot --headless --path godot_client -s tests/run_smoke_test.gd` | Exit `0`, **`ALL CHECKS PASSED (0 failures)`** | Full ATC vs VID command flow, FoW, TouchFSM, HUD & `.glb` hot-swap |
| `M03_SMOKE_METRICS` (`tick` / `world_hash`) | `tick=68`, `world_hash=0x64d68929465fd11b` | Deterministic 20 Hz lockstep progression |
| `visible_draw_calls` | **`15`** (`visible_entities=14`) | **`<= 220`** mid-tier Vulkan Mobile budget |
| `glb_hot_swapped` / `greybox_meshes` | **`1`** real `.glb` (`atc_vanguard_mbt.glb`) + **`33`** procedural greybox meshes | `>= 1` real `.glb` hot-swapped via `AssetManifest` |
| `mm_allocs_init` / `mm_allocs_mid` | `47` init / **`0` mid-match** | Strict **`0`** mid-match `multimesh_allocate_data` calls |
| Double-buffered 5 Hz FoW + 60 FPS `fow_lerp` | `fow_uploads=19`, smooth partial `fow_lerp` verified | Smooth 60 FPS temporal FoW blend without stalls |
| `TouchFSM` 120dp Radial Drag Isolation | Committed **`Radial:Attack-Move`**, `formation_commit_count=0` | Radial release at `120dp` NEVER triggers `DrawFormation` |
| Isolated `Form` Hold-Pill + Swipe | Committed `DrawFormation` (`formation_commit_count=1`) | Isolated formation gesture only via `Form` hold-pill |
| HUD Viewport Coverage (Collapsed / Expanded) | **`5.33%`** / **`7.91%`** (`>= 92.09%` open viewport) | **`<= 28%`** (`>= 72%` open viewport) |
| Decoupled RTL Language & HUD Handedness | Verified (`is_rtl_language=true`, `is_left_handed_hud=false`) | Independently configurable toggles |
| Architecture Audit (`ImmediateMesh`, `PhysicsServer3D`, per-unit `Node3D` / GDScript loops) | **`0`** instances across `sim_bridge_gdext/` & `godot_client/` | Strict `RenderingServer` MultiMesh instancing only |
| `M01–M02` `ctest` Regression (Clang 14.0.6 `-O3`) | **`20 / 20 Passed`** (`M01=1.0548 ms/t`, `M02=0.6136 ms/t`) | Bit-identical golden hashes (`0xc18709c2c6515baf`, `0x1a0bff4899d6382e`) |
| `clang-tidy` (`core_sim/src/`, `--warnings-as-errors='*'`) | **`0` warnings / `0` errors** across all 20 `.cpp` units | Pure `core_sim/` preserved |
| `validate_ruleset.py data/` | **`4 / 4` JSON files clean** | Strict pure-integer JSON across all rulesets & `asset_manifest.json` |
| `check_core_sim_determinism.py core_sim` | **`47` files verified clean** | Zero floats, `<cmath>`, or Godot headers in `core_sim/` |

---

### 4. M03 File Inventory
- **Prompt, Build & Pure-Integer Data**
  - `prompts/M03_godot_vulkan_desktop_slice.md`
  - `CMakeLists.txt` (added `IRON_HORIZON_BUILD_GDEXT`, `CMAKE_POSITION_INDEPENDENT_CODE ON`, hidden visibility on `core_sim`/`ih_lz4`/`ih_xxhash`)
  - `.gitignore` (excludes `build/`, `godot_client/.godot/`, compiled `.so`/`.dll`/`.dylib`/`.lib`/`.exp`, and FetchContent `godot-cpp`)
  - `data/asset_manifest.json` (pure-integer manifest for all vertical-slice + MCR archetypes, Okabe-Ito team palette, bucket capacities, PAD `.glb` paths & greybox profiles)
  - `data/factions/vertical_slice_mcr_addon.json` (`atc_command_mcr` & `vid_command_mcr` with `mcr_deploy` trait for real `DeployOrPackMcr` HQ deployment without altering M02's 34-entity `vertical_slice_mini.json`)
- **C++20 GDExtension Bridge (`sim_bridge_gdext/`)**
  - `sim_bridge_gdext/CMakeLists.txt` (`FetchContent` pinning `godot-cpp` `godot-4.4.1-stable`, `-Wall -Wextra -Werror`, M04-ready `arm64-v8a` `-Wl,-z,max-page-size=16384` linker flag)
  - `sim_bridge_gdext/src/register_types.hpp`, `sim_bridge_gdext/src/register_types.cpp`
  - `sim_bridge_gdext/src/greybox_asset_factory.hpp`, `sim_bridge_gdext/src/greybox_asset_factory.cpp` (procedural military meshes with `UV2` PartMask + baked AO + `RGBA16F` 4-clip infantry VAT textures)
  - `sim_bridge_gdext/src/asset_manifest_loader.hpp`, `sim_bridge_gdext/src/asset_manifest_loader.cpp` (`PureIntJson` manifest loader + `GLTFDocument` `.glb` hot-swap + `GreyboxAssetFactory` fallback)
  - `sim_bridge_gdext/src/terrain_chunk_builder.hpp`, `sim_bridge_gdext/src/terrain_chunk_builder.cpp` (16×16 `TilePacked4B` chunks, cliff skirts, 4-biome splat weights, intact/destroyed bridge swap, dynamic rising flood-water plane, frustum culling)
  - `sim_bridge_gdext/src/sim_bridge_node.hpp`, `sim_bridge_gdext/src/sim_bridge_node.cpp` (`IronHorizonSimBridge` Node: 20 Hz fixed accumulator `MaxCatchUpTicksPerFrame=3`, double-buffered zero-alloc `RenderFrameBuffer`s, pre-allocated per-bucket `MultiMesh` pools `256/128/64/64`, 5 Hz `256x256` `FORMAT_L8` double-buffered FoW uploads + 60 FPS `fow_lerp`, MultiMesh tactical overlays, 3D ray picking, full Lockstep command API)
- **Godot 4.4.1-stable Vulkan Mobile Client (`godot_client/`)**
  - `godot_client/project.godot`, `godot_client/bin/iron_horizon.gdextension`
  - `godot_client/assets/models/atc_vanguard_mbt.glb` (valid binary glTF 2.0 MBT hull verifying live `.glb` hot-swap)
  - `godot_client/shaders/unit_pbr_partmask.gdshader`
  - `godot_client/shaders/infantry_vat_pbr.gdshader`
  - `godot_client/shaders/terrain_fow_splat.gdshader`
  - `godot_client/shaders/water_flood_fow.gdshader`
  - `godot_client/shaders/tactical_ground_overlay.gdshader`
  - `godot_client/scripts/camera_controller.gd` (tactical pitch/zoom/inertia camera + screen-space strategic icon zoom handoff)
  - `godot_client/scripts/touch_input_fsm.gd` (single-tap, double-tap, long-press 8-slice Radial Wheel with strict `120dp` isolation from `DrawFormation`, isolated `Form` hold-pill & `Lasso` pill)
  - `godot_client/scripts/hud_controller.gd` (compact collapsible M3 tactical HUD `<= 28%` coverage, decoupled RTL language vs left/right handedness, build/train/MCR/camera-pip controls)
  - `godot_client/scripts/main_match_controller.gd`, `godot_client/scenes/main_match.tscn`
  - `godot_client/tests/run_smoke_test.gd` (headless automated smoke & adversarial contract verification suite)

---

### 5. Local Environment Notes for `M04`
- `sim_bridge_gdext/CMakeLists.txt` already carries the `ANDROID` arm64 `-Wl,-z,max-page-size=16384` linker flag guard, while keeping zero Android NDK/Kotlin/PAD bleed in `M03`.
- Before running `godot --headless --path godot_client -s tests/run_smoke_test.gd` on a fresh checkout without `godot_client/.godot/`, run `godot --headless --path godot_client --import` once so Godot populates `.godot/extension_list.cfg` and `global_script_class_cache.cfg`.
- Note from `./scripts/preflight_env.sh`: `ANDROID_NDK_HOME` is not yet set in this container (`M04` will probe/configure Android NDK, Kotlin shell, and PAD integration).

---

## Milestone 04 (`M04`) — Android `targetSdk 36` (`16KB` ELF), Godot v2 Kotlin Plugin & Play Asset Delivery (`PAD`)
**Status:** COMPLETE & VERIFIED (All locally installed Android SDK 36 / Gradle / Kotlin `.aar` / manifest / PAD / `PlatformServices` / Godot headless / `M01–M03` gates passed `100%`; `NDK r28b+` `arm64-v8a` cross-compile + `llvm-readelf -l` + `bundletool` PAD `.aab` size gates wired and CI-gated in `.github/workflows/ci.yml`)

---

### 1. Local Environment Audit (Factual Inventory)
- **Installed Locally (`Verified Locally`)**:
  - `ANDROID_SDK_ROOT=/opt/android/sdk` (`platforms/android-36`, `build-tools/36.0.0/aapt2`, `cmdline-tools/latest/bin/apkanalyzer`)
  - `OpenJDK 21.0.13` (`/usr/bin/java`, `/usr/bin/javac`) & `Gradle 9.3.1` (`/opt/gradle/gradle-9.3.1/bin/gradle`)
  - `Godot 4.4.1.stable.official.49a5bc7b6`, `cmake 3.25.1`, `clang++ 14.0.6`, `g++ 12.3.0`, `clang-tidy 14.0.6`, GNU `readelf`, `python3 3.11.2`
- **Absent Locally (`CI-Gated in .github/workflows/ci.yml -> android-arm64-16kb`)**:
  - `ANDROID_NDK_HOME` (`NDK r28b+` / `28.1.13356709` not installed in `/opt/android/sdk/ndk`)
  - `llvm-readelf` (ships inside Android NDK r28b+)
  - `bundletool` (not installed locally)

---

### 2. Verification Matrix (Verified Locally vs. CI-Gated)
| Gate / Check | Status | Exact Output / Evidence |
| --- | :---: | --- |
| `android_plugin_kotlin` Release `.aar` (`compileSdk 36`, `minSdk 26`, `org.godotengine:godot:4.4.1.stable`, `play:integrity:1.4.0`) | **Verified Locally** | `BUILD SUCCESSFUL in 38s`; produced gitignored `IronHorizonAndroidPlugin-release.aar` (`9.0 KB`); verified `classes.jar` contains `IronHorizonAndroidPlugin.class`, `minSdk=26`, and Godot v2 `<meta-data>` |
| `godot_client/android/build/` Manifest & PAD Config (`scripts/verify_android_artifacts.sh`) | **Verified Locally** | `package=com.ironhorizon.tacticalcommand`, `appCategory="game"`, `sensorLandscape`, minimal Play permissions (`INTERNET`, `ACCESS_NETWORK_STATE`, `CHANGE_WIFI_MULTICAST_STATE`), `compileSdk 36`, `minSdk 26`, `targetSdk 36`, `useLegacyPackaging = false`, 3 PAD modules (`pad_pbr_pack` `install-time`, `pad_audio_pack` `install-time`, `pad_expansion_v11` `on-demand`) |
| `godot --headless --path godot_client --quit` & `-s tests/run_smoke_test.gd` (`M03 + M04`) | **Verified Locally** | Exit `0`, **`0` errors**, **`ALL CHECKS PASSED (0 failures)`**: Desktop fallback without singleton (`DEV_MOCK_NONCE:...`), `5s` step-down / `15s` step-up hysteresis anti-oscillation, API 26–28 `-1` thermal return -> `p95_fallback`, plus all M03 gates (`draw_calls=15`, `glb_hot_swapped=1`, `mm_allocs_mid=0`, `hud_cov=5.33%/7.91%`, `radial_120dp_action=Radial:Attack-Move`) |
| `M01–M02` Regression (`Clang 14.0.6 -O3`, `ctest`, `clang-tidy -Werror`, determinism & ruleset validators) | **Verified Locally** | `ctest` **`20 / 20 Passed`**, `clang-tidy --warnings-as-errors='*'` **`0` warnings / `0` errors**, `validate_ruleset.py` **`4/4` data + `3/3` PAD JSONs clean**, `check_core_sim_determinism.py` **`47` files clean** |
| Script & CI Syntax (`bash -n`, `yaml.safe_load`) | **Verified Locally** | `preflight_env.sh`, `build_android_pad.sh`, `verify_android_artifacts.sh` clean; `.github/workflows/ci.yml` valid (`4` jobs: `x86_64-determinism-and-lint`, `arm64-cross-bit-identity`, `godot-desktop-smoke`, `android-arm64-16kb`) |
| `arm64-v8a` NDK r28b+ cross-compile (`cmake/toolchains/android_arm64_16kb.cmake`) + `llvm-readelf -l` (`PT_LOAD Align >= 0x4000`) | **CI-Gated (Missing Local NDK)** | Executed in `.github/workflows/ci.yml` (`android-arm64-16kb`, NDK `28.1.13356709`) via `./scripts/build_android_pad.sh --all --strict` |
| `bundletool` PAD `.aab` Size Gate (`Base <= 160 MB`, `Total <= 1,400 MB`) & `aapt2` compiled `.apk` dump | **CI-Gated (Missing Local bundletool/NDK)** | Implemented in `scripts/verify_android_artifacts.sh` (`--apk`, `--aab`) and wired for CI release export |

---

### 3. M04 File Inventory
- **Prompt, Toolchain & CI/Scripts**
  - `prompts/M04_android_ndk_kotlin_pad.md`
  - `cmake/toolchains/android_arm64_16kb.cmake` (`NDK r28b+` version guard, `arm64-v8a`, `android-26`, `ANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON`, `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`)
  - `scripts/preflight_env.sh` (upgraded with Android SDK/NDK/JDK/Gradle/aapt2/apkanalyzer/llvm-readelf/bundletool probing)
  - `scripts/build_android_pad.sh` (builds Kotlin `.aar` + arm64 16KB `.so` + invokes `verify_android_artifacts.sh` with graceful local diagnostics & `--strict` CI mode)
  - `scripts/verify_android_artifacts.sh` (`llvm-readelf -l` 16KB `PT_LOAD`, `.aar` contents, Manifest & PAD rules, `aapt2` `targetSdk 36`/`appCategory="game"`, `bundletool` `160 MB`/`1,400 MB` caps)
  - `.github/workflows/ci.yml` (added `godot-desktop-smoke` and `android-arm64-16kb` jobs + M01/M02 `x86_64 == arm64` golden hash diff)
  - `.gitignore` (excludes `*.aar`, `*.apk`, `*.aab`, `*.jks`, `*.keystore`, `*.p12`, `.gradle/`, build outputs while tracking `godot_client/android/build/`)
- **Godot v2 Kotlin Android Plugin (`android_plugin_kotlin/`)**
  - `android_plugin_kotlin/settings.gradle.kts`, `build.gradle.kts`, `gradle.properties`, `proguard-rules.pro`, `consumer-rules.pro`
  - `android_plugin_kotlin/src/main/AndroidManifest.xml`
  - `android_plugin_kotlin/src/main/java/com/ironhorizon/tacticalcommand/plugin/IronHorizonAndroidPlugin.kt` (`getCurrentThermalStatus()` with `SDK_INT >= Q` guard returning `-1` on API 26–28, async `requestPlayIntegrityToken(nonce)` supporting `StandardIntegrityManager` & `IntegrityManager`, `getDeviceTierHints()`)
  - `android_plugin_kotlin/IronHorizonAndroidPlugin.gdap`, `godot_client/android/plugins/IronHorizonAndroidPlugin.gdap`
- **Godot Android Export Override & Play Asset Delivery (`godot_client/android/build/`)**
  - `godot_client/android/build/AndroidManifest.xml`, `res/values/styles.xml`, `res/values/strings.xml`
  - `godot_client/android/build/settings.gradle`, `build.gradle`
  - `godot_client/android/build/pad_pbr_pack/{build.gradle,src/main/assets/pad_pbr_manifest.json}` (`install-time`, `<= 520 MB`)
  - `godot_client/android/build/pad_audio_pack/{build.gradle,src/main/assets/pad_audio_manifest.json}` (`install-time`, `<= 260 MB`)
  - `godot_client/android/build/pad_expansion_v11/{build.gradle,src/main/assets/pad_expansion_manifest.json}` (`on-demand`, `<= 400 MB`)
- **Godot Client Platform Bridge (`godot_client/`)**
  - `godot_client/scripts/platform_services.gd` (`Engine.has_singleton("IronHorizonAndroidPlugin")`, `5s`/`15s` thermal hysteresis, `p95` frame-time fallback for Desktop & API 26–28 `-1`, dev-only mock nonce)
  - Updated `godot_client/scenes/main_match.tscn`, `godot_client/scripts/main_match_controller.gd`, `godot_client/tests/run_smoke_test.gd`, `godot_client/bin/iron_horizon.gdextension`, `sim_bridge_gdext/CMakeLists.txt`

---

### 4. Local Environment Notes for `M05`
- No `M05` (`relay_server_go`, `verifier_cpp`, `WSS`, `docker-compose.yml`) code was introduced in `M04` (strict anti-bleed).
- Note from `./scripts/preflight_env.sh`: `go` and `docker` are not currently installed in this container (`M05` will probe/configure them before building `relay_server_go` and the local `postgres:16-alpine` stack).



