# IRON HORIZON: TACTICAL COMMAND — MASTER ARCHITECTURE & GAME DESIGN SPECIFICATION (v4.2)

> **Usage**: This document is the single source of truth (`docs/SPEC.md`) referenced by all `10` standalone Milestone execution prompts (`3` Waves / `19` Sub-Sessions & `19` clean commits, `prompts/M01_*.md` through `prompts/M10_*.md`) and `AGENTS.md`. Every architectural invariant, Rust (`Edition 2024`, `#[repr(C)]`) ABI contract, binary layout, gameplay formula, socket coordinate, and `149/149` entity blueprint below is normative.

---

## 0. CANONICAL PROJECT PARAMETERS
```json
{
  "game_title": "IRON HORIZON: TACTICAL COMMAND",
  "package_id": "com.ironhorizon.tacticalcommand",
  "spec_version": "4.2",
  "engine": "Godot 4.4.1-stable (Pinned Release Tag — Vulkan Mobile primary + Compatibility GLES3 fallback; Node3D Orthographic 2.5D)",
  "rust_toolchain": "stable (Edition 2024, pinned via rust-toolchain.toml with rustfmt, clippy, llvm-tools-preview; Cargo.lock committed)",
  "godot_rust_gdext": "godot (gdext v0.5+, features = [\"api-4-4\", \"experimental-threads\"], entry_symbol = \"gdext_rust_init\")",
  "visual_architecture": "2.5D True 2:1 Dimetric Orthographic (30.00 deg Pitch; 48x24 px Tile Diamond; 24 px Integer Elevation Step; 3D Pixel-Textured Heightfield/Bridges/Water + Match-Scoped Pre-rendered 2D Pixel Art MultiMesh Atlases with FORMAT_RGBA8 FrameRect LUT, 3x3x3 View-Space Bevel Normal & Lossless RGBA8 TeamMask/3D Voxel AO)",
  "art_bake_pipeline": "Primary: MagicaVoxel (.vox, ephtracy/voxel-model MIT spec: SIZE/XYZI/RGBA/MATL/nTRN-nGRP-nSHP, 1 Voxel = 10 cm, separated hull & turret nodes + Clean-Room 5-Slot Modular Voxel Paper-Doll Infantry/Hero Rig & Shared 6-Part Pure-Int Articulated 128-Frame Pose Rig [24x24 px, >=1px margin, 0 RGBA16F VAT, 0 Universal-LPC GPL/CC-BY-SA assets/JS], [0,0,0] center sockets) -> Deterministic Orthographic Voxel Raycaster in #![forbid(unsafe_code)] crates/xtask (plus miniaturized principle in M03b GreyboxPixelAtlasFactory) | Offline VFX Flipbook Source: winkidney/pixelfx-godot (MIT, seeded dual color + light buffers in assets_raw/vfx_sheets/ or deterministic Rust synthesis -> vfx_flipbook_atlas <= 2048x2048, 0 runtime addons/pixelfx or Node2D VFX) | Secondary/Auxiliary: pixelforge-mcp (2D HUD/Codex icons & 64x64 terrain tilesets)",
  "simulation_runtime": "Unified Rust Cargo Workspace: #![no_std] + #![forbid(unsafe_code)] Deterministic Core (crates/wire_protocol + crates/core_sim) + godot-rust GDExtension (crates/sim_bridge_gdext) + Thin GDScript UI",
  "backend_and_tooling": "Async Rust WSS/TLS 1.3 Relay (crates/relay_server_rs: tokio + axum/tokio-tungstenite + pure-Rust rustls [default-features=false + rustls-rustcrypto/rustls-pure, 0 OpenSSL/C] + tokio-postgres/sqlx) + Standalone Verifier CLI (crates/verifier_rs) + #![forbid(unsafe_code)] Unified Build/Architecture-Audit/Determinism/Vox-Bake CLI (crates/xtask: check-architecture [<1s], check-determinism, check-zero-fp-obj, validate-ruleset, gen-official-maps, pixel-bake, pack-pad — with --self-test falsification probes)",
  "android_native_plugin": "Godot v2 Kotlin Android Plugin (.aar via Gradle using compileOnly Godot lib) with Safe Desktop/Quick-Export Fallback",
  "android_ndk": "r28b+ via cargo-ndk (minSdk 26; RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384'; zero libc++_shared.so dependency; custom 16KB SCons libgodot_android.so or official 16KB template for Play Store release)",
  "android_gradle_jdk": "JDK 17 (/usr/lib/jvm/java-17-openjdk-amd64) for stock Godot 4.4.1 template, OR Gradle 8.11.1+ / AGP 8.9+ + JDK 21 for compileSdk 36 & 16KB zipalign",
  "android_abi": "arm64-v8a (Release/Phones) + optional x86_64 (Local Emulator Debug)",
  "min_android_sdk": 26,
  "target_android_sdk": 36,
  "android_app_category": "game",
  "hardware_floor": "Budget-to-Mid Android (3-4 GB RAM, Vulkan 1.1+ or GLES3 Mobile GPU)",
  "dev_workflow": "Desktop-First (Linux/WSL or Windows Cargo Workspace + cargo xtask + Godot Desktop + xvfb-run Mesa lavapipe/llvmpipe >=60-Frame Visual Receipts & Vulkan<->GLES3 Structural Parity + #[cfg(feature = \"dev_inspector\")] Frame Inspector) + Preflight Script + Direct ADB .apk Phone/Emulator Test + Real-Device Android Gate after M04 + GitHub Actions CI",
  "sim_tick_rate_hz": 20,
  "sim_tick_budget_local_ms": 1.2,
  "sim_tick_budget_ci_ms": 3.0,
  "lockstep_turn_rate_hz": 10,
  "command_opcodes": 30,
  "max_player_turn_cmds": 16,
  "max_player_turn_bytes": 2048,
  "render_fps_modes": [60, 45, 30],
  "tile_size_cm": 300,
  "elevation_step_cm": 300,
  "camera_dimetric_2to1": { "azimuth_cdeg": 4500, "pitch_cdeg": 3000, "tile_diamond_px": [48, 24], "effective_projection_scale_formula": "16 / sqrt(2) px/m (~11.3137)", "elevation_step_visual_px": 24, "vertical_px_per_logical_m": 8 },
  "sprite_directions": { "vehicle_hull": 16, "vehicle_turret": 16, "colossus_turret": 32, "strike_jet_bank_states": 3, "infantry": 8, "building": 1 },
  "total_canonical_entities": { "faction_structures": 48, "faction_units": 87, "neutral_and_sub_entities": 14, "total": 149 },
  "max_sim_entities_match": 600,
  "max_render_projectiles": 384,
  "max_player_selection": 200,
  "max_native_weapons_per_entity": 2,
  "max_draw_calls_mid": 140,
  "max_draw_calls_high": 180,
  "max_vram_mb_mid": 256,
  "max_vram_mb_high": 384,
  "packaging_model": "Direct .apk (Dev/ADB Phone & Emulator Testing) + Google Play Asset Delivery (.aab PAD with external pixel_pack.pck & audio_pack.pck)",
  "base_aab_size_cap_mb": 160,
  "install_time_pack_cap_mb": 500,
  "total_pad_budget_mb": 940,
  "ws_buffer_size_bytes": 2097152,
  "ws_snapshot_chunk_bytes": 32768,
  "ws_snapshot_max_bytes": 1048576,
  "checkpoint_turn_interval": 100,
  "checkpoint_snapshot_ring_slots": 2,
  "stalemate_quiet_ticks": 6000,
  "stalemate_warning_ticks": 2400,
  "lag_ux_thresholds_ms": { "subtle_indicator_ms": 1000, "connection_info_panel_ms": 2000 },
  "replay_fast_forward_budget_ms": 8,
  "execution_milestones": 10,
  "execution_sub_sessions": 19,
  "monetization_policy": "ZERO_PAY_TO_WIN"
}
```

---

## 1. PRIORITY HIERARCHY & NON-NEGOTIABLE ARCHITECTURAL INVARIANTS

### Priority Hierarchy
- **`P0` — Release-Blocking Invariants**: Bit-exact cross-architecture (`x86_64 == arm64`) `#![no_std]` + `#![forbid(unsafe_code)]` Rust determinism (`Fixed64` saturated `mul`/`div` using native `i128`/`u128` with `div(ZERO, ZERO) == ZERO`, CLZ `leading_zeros()` `sqrt`, `sin`/`cos`/`atan2`, enforced by the **3-Part Rust Zero-FP & Determinism Gate**), zero-alloc double-buffered `10`-slice `extract_render_state` (`v4.2`, verified via `#[global_allocator] CountingAllocator`), `TilePacked4B` + `TerrainGrid` side-table parity, entity-center `[0,0,0]` socket tables, `targetSdk 36` + `16KB` ELF alignment via `cargo-ndk` (`zero libc++_shared.so` dependency), `2.5D` `30.00°` Dimetric `48×24 px` Pixel (`Vulkan Mobile` + `GLES3` fallback verified via `xvfb-run` Mesa `lavapipe`/`llvmpipe`) frame/VRAM/draw-call budgets (`<=140` DC / `<256 MB` VRAM Mid), collision-free Touch FSM, shared `#![no_std]` `crates/wire_protocol` (`CommandHeader 36B + unit_ids[<=200]`, `30` opcodes, `<= 16 cmds` & `<= 2048 B/turn/player`, explicit `to_le_bytes`/`from_le_bytes`, zero client/server wire duplication), `HashCheckpoint`-verified `2 MB` chunked `WSS` reconnect with **client & server periodic `Lz4Snapshot` retention**, `CmdAttackGhostFootprint` fog gate, Fail-Closed `#[cfg(feature = "dev_mock_attestation")]` (`default = []`), **checkpoint-resumed `verifier_rs` bounded Subprocess Pool (`RLIMIT_CPU`/`RLIMIT_AS`)**, and `0` code stubs.
- **`P1` — Full `v1.0` Gameplay & Content**: Data-driven `FactionRegistry` (`149/149` closed canonical entities = `87` faction units [`60` base + `18` `"extends"` variants + `9` exclusive prototypes] + `48` faction structures [`45` buildable + `3` HQs] + `14` neutral/sub-entities; `3` Superweapons; `9` Doctrines; `9` Sub-Commanders; `3`-Tier General Powers; `3` Building Upgrades; `5` Baseline Counter Floor pillars), SAGE-style composable `Trait/Module` engine, full Tech Tree, `7x8` verified counter matrix, `4` official maps (Bridges, Hydro Dams, Naval), `4`-layer Adaptive AI (pre-allocated zero-alloc command buffer), `ScenarioRunner` + `7` scenarios, `Protected <=24ch` `Opus 48 kHz` audio engine, and Ranked/Custom/LAN multiplayer.
- **`P2` — Secondary Polish & Tooling**: Touch Map Editor (`20`-step Undo/Redo + `IronHorizonMapEditorBridge` GDExtension), `2D` Tactical `Codex`, cosmetic Faction Mastery trims, and automated headless MagicaVoxel (`.vox`) orthographic voxel-raycasting + offline `winkidney/pixelfx-godot` (`MIT`) dual-buffer VFX flipbook baking tooling (`cargo xtask pixel-bake` & `pack-pad` in `#![forbid(unsafe_code)]` `crates/xtask` + `tools/pixel_bake_pipeline/` + `assets_raw/{voxels,vfx_sheets}/` + auxiliary `tools/pixelforge/` icons/tilesets).

### 7 Absolute Architectural Invariants
1. **Strict Layer Isolation (`crates/wire_protocol` -> `crates/core_sim` -> `crates/sim_bridge_gdext` -> `godot_client/`), Language Boundaries & Canonical Coordinate/Angle Law**:
   - **Unified Rust Cargo Workspace (`Cargo.toml`, `Edition 2024`, `Cargo.lock` committed)**: Replaces all C++20, C, CMake, Go, and Python build/bake scripts with `6` workspace crates: `crates/wire_protocol`, `crates/core_sim`, `crates/sim_bridge_gdext`, `crates/verifier_rs`, `crates/relay_server_rs`, and `#![forbid(unsafe_code)]` `crates/xtask`. Only irreplaceable domain languages remain within strict boundaries: `GDShader` (`godot_client/shaders/*.gdshader`), minimal `Kotlin` (`android_plugin_kotlin/` with `compileOnly` Godot lib for Android Thermal API & Play Integrity SDK), thin `GDScript` (`godot_client/scripts/*.gd` & `tests/*.gd`), `SQL` (`supabase/`), thin wrapper shell scripts (`scripts/*.sh` invoking `cargo` / `cargo xtask`), and auxiliary `tools/pixelforge/` MCP configs (`2D` icons & terrain tilesets).
   - `crates/wire_protocol` is `#![no_std]` + `#![forbid(unsafe_code)]`, shared across client (`sim_bridge_gdext`), simulation (`core_sim`), arbiter (`verifier_rs`), and server (`relay_server_rs`) with **zero wire-protocol duplication**.
   - `crates/core_sim` is `#![no_std]` + `extern crate alloc;` + `#![forbid(unsafe_code)]` with **zero Godot bindings, zero OS/filesystem/network/time/thread I/O (`std` is absent at the compiler level!), and zero mutable global/static state** (`MatchTransport` lives in `crates/sim_bridge_gdext/src/net/match_transport.rs`, never in `core_sim`!). Its only permitted dependencies are `wire_protocol` and two pure safe-Rust `#![no_std]` crates: **`lz4_flex`** (`default-features = false, features = ["safe-encode", "safe-decode", "checked-decode"]` — omitting `"alloc"` so even `block::compress_into`/`decompress_into` run with `0` heap allocations!) and **`xxhash-rust`** (`default-features = false, features = ["xxh64"]`).
   - `crates/sim_bridge_gdext` (`cdylib` via `godot` / `gdext` pinned to `api-4-4` for `Godot 4.4.1-stable` and `experimental-threads` as needed, `default = []`) enforces `#![deny(unsafe_code)]` crate-wide, confining the **sole** permitted `#[allow(unsafe_code)]` strictly to a private GDExtension entry-point submodule (`#[allow(unsafe_code)] mod gdext_entry { ... #[gdextension] unsafe impl ExtensionLibrary ... }`) in `src/lib.rs` (covering `#[gdextension]`'s macro-emitted `unsafe impl` and `gdext_rust_init` FFI symbol). In default builds (`default = []`), `IronHorizonSimBridge` exposes `current_tick()` and lossless `16`-char lowercase hex `get_split_sub_hashes_hex()` (`"0x{:016x}"` strings avoiding JSON/`Variant` `f64` truncation above `2^53`), while its structured dev-only frame diagnostic API (`dump_dev_frame_inspection_json`, §8.4) is compiled **exclusively** behind non-default Cargo feature **`#[cfg(feature = "dev_inspector")]`** (`default = []`), keeping release/PAD builds and `crates/core_sim` `100%` free of diagnostic serialization code.
   - **Fast `< 1s` Unified Architectural Isolation Gate (`cargo xtask check-architecture`)**: Parses workspace `Cargo.toml` manifests + `Cargo.lock` + offline resolved Cargo feature graphs (`cargo tree -e features --offline` / `cargo metadata --format-version 1 --offline`, because `Cargo.lock` omits pure feature flags like `lz4_flex`'s `"alloc"`), `godot_client/`, `assets_raw/`, `tools/`, `crates/`, and milestone-present `data/*.json` in **`< 1s`** (`100%` pure safe Rust, `0` external scripting runtimes), failing non-zero on:
     1. *Cargo Workspace Dependency Direction & Pure-Rust Supply Chain*: `wire_protocol` has `0` workspace/external runtime dependencies; `core_sim` depends **exclusively** on `wire_protocol`, `lz4_flex` (`default-features = false`, verified `0` direct or feature-unified `"alloc"` / `"std"` activation), and `xxhash-rust` (`default-features = false, features = ["xxh64"]`); `verifier_rs` & `relay_server_rs` never depend on `godot`/`sim_bridge_gdext`; `dev_inspector` (`sim_bridge_gdext`) and `dev_mock_attestation` (`relay_server_rs`) are strictly excluded from `default = []`; and the resolved dependency tree contains **`0` C/C++ build-script or native C crates (`cc`, `cmake`, `openssl`, `openssl-sys`, `ring`, `aws-lc-sys`, `aws-lc-rs`, `libsqlite3-sys`, `zstd-sys`, `bzip2-sys`, `curl-sys`, `freetype-sys`)** — permitting pure-Rust OS syscall/ABI binding crates (`libc`, `linux-raw-sys`, `windows-sys`) strictly in `std` host/server crates (`xtask`, `sim_bridge_gdext`, `verifier_rs`, `relay_server_rs`) and NEVER in `#![no_std]` `wire_protocol` or `core_sim`.
     2. *`godot_client/`, Asset & Bridge Structural/Textual Bans*: Rejects `INSTANCE_COLOR` anywhere in `godot_client/shaders/**/*.gdshader`, `ImmediateMesh`, `addons/pixelfx*`, `PixelFx2D`, `PixelFxAct2D`, `PixelFxParticles2D`, `PixelFxParticlesAct2D`, `PatchPixel*`, `Universal-LPC` / `universal-lpc` / `liberatedpixelcup` / `sheet_definitions` / `.js` generator scripts or word-bounded copyleft (`GPL-2`/`GPL-3`/`GPLv`/`GNU General Public License`, `CC-BY-SA`, `OGA-BY`) asset/license sidecars across file/directory paths and UTF-8 text/JSON/script/license files in `godot_client/`, `assets_raw/`, & `tools/` (explicitly excluding root/spec Markdown docs `docs/`, `prompts/`, `AGENTS.md`, `README.md`, `crates/xtask/`'s own audit/`--self-test` fixtures, and raw compressed binary `.png`/`.vox`/`.pck`/`.ogg`/`.wav` or Base64 `lz4` bytes), `RGBA16F` VAT, `FORMAT_RGBA16UI`, mid-match `multimesh_allocate_data` / `set_instance_count` outside one-time match-init pool allocation, multiple `#[allow(unsafe_code)]` attributes in `sim_bridge_gdext`, or standalone substitute Android app directories (`app/src/main`, Jetpack `Compose`, `WebView`, or `2D Canvas` mock UIs).
     3. *Milestone-Aware Cross-Reference Integrity*: Validates `100%` entity/socket/visual-parent ID parity across `data/sockets_m02_tables.json`, `data/factions/*.json` (+ `data/neutral_and_sub_entities.json`), and `data/asset_manifest.json` whenever present (`M02` vertical slice through `M07`/`M09`/`M10` full `149/149` canonical entities).
   - Simulation ticks at **`20 Hz` (`50 ms`/tick; `20 ticks = 1.0s`)**. Online Lockstep command turns execute at **`10 Hz` (`100 ms = 2 SimTicks`)**: Lockstep Turn `k` applies its validated `LockstepCommandView` batch deterministically at the start of **SimTick `2*k`** (and an empty command slice on SimTick `2*k + 1`); `HashCheckpoint[T]` (`T = 0, 100, 200, ...`) hashes at **`current_tick() == 2*T`** (immediately after SimTick `2*T - 1` completes and before Turn `T` executes; `T = 0` hashes post-init at `current_tick() == 0` before SimTick `0`).
   - **Canonical World Scale, Coordinates & `0 cdeg` Angle Convention**:
     - `1.0 Fixed64` (`Fixed64::ONE = 1_i64 << 32`) `= 1.0 World Meter = 100 cm`. **`1 Logic Tile = 3.0 Meters = 300 cm`**; **`1 Logical Elevation Tier = 3.0 Meters = 300 cm`**.
     - `core_sim` uses **`Z-up`** coordinates (`+X` = East, `+Y` = South / Structure Front Apron, `+Z` = Altitude Up).
     - All simulation headings use `i16` centidegrees normalized to **`(-18000, +18000]`** matching `atan2(dy, dx)` directly: **`0 cdeg` = `+X` (East)**, **`+9000 cdeg` = `+Y` (South / Front Apron / Airfield Takeoff Runway)**, **`±18000 cdeg` = `-X` (West)**, **`-9000 cdeg` = `-Y` (North)** (`dx = speed * cos(yaw)`, `dy = speed * sin(yaw)`).
     - **Canonical `core_sim` (`Z-up`) -> Godot (`Y-up`, Right-Handed) Mapping**: `X_g = x_cm / 100.0` (East -> `+X`), `Z_g = y_cm / 100.0` (South -> `+Z`), `Y_g = (z_cm / 100.0) * (sqrt(6.0) / 3.0)` (Up -> `+Y`, giving an exact integer **`8 px / logical meter` = `24 px` per `300 cm` tier** under the `30.00°` dimetric camera with zero mixels!), and horizontal rotation `yaw_g_rad = -(yaw_cdeg * PI / 18000.0)` around `+Y_g` relative to `+X_g`.
   - `GDScript` is strictly limited to UI, Menus, Lobby HTTP/WS glue, Android Plugin singleton calls, and Camera/Touch input (**`0` per-unit/per-VFX `GDScript` loops, `0` runtime `addons/pixelfx` or `Node2D` VFX**).
2. **Compile-Time Determinism & 3-Part Rust Zero-FP Gate**:
   - Determinism inside `crates/core_sim` and `crates/wire_protocol` is enforced simultaneously by a **3-part automated Rust gate**:
     1. **Structural Compiler Isolation & Clippy Lints**: Enforce `#![no_std]` + `extern crate alloc;` + `#![forbid(unsafe_code)]` (making `std::fs`, `std::net`, `std::time`, `std::thread`, `std::collections::{HashMap, HashSet}`, and `static mut` impossible at the compiler level) AND `#![deny(clippy::float_arithmetic, clippy::float_cmp, clippy::float_cmp_const, clippy::lossy_float_literal)]`, verified across the workspace via `cargo clippy --workspace --all-targets -- -D warnings`.
     2. **Real `syn` AST Audit (`cargo xtask check-determinism`)**: Parses every `.rs` file in `crates/core_sim/src/**/*.rs` and `crates/wire_protocol/src/**/*.rs` into a full `syn` syntax tree and fails CI immediately on ANY occurrence of: `f32`, `f64`, floating-point literals (`1.5`, `1.0`, `1e3`), casts `as f32`/`as f64`, `core::f32`/`core::f64` paths, architecture-sized `isize` anywhere or `usize` in `struct`/`enum` fields, `type` aliases, `const`/`static` items, `fn`/`trait` signatures, `let` type annotations, or arithmetic/bitwise/shift operands (mandating explicit fixed-width `u32`/`i32`/`u64`/`i64`/`u128`/`i128` for 100% cross-architecture parity, while permitting narrow `as usize` strictly inside slice/array indexing/slicing/`.get(...)` expressions and immediate `.len() as u32`/`as u64` narrowing), pointer-address comparisons/sorting, `HashMap`/`HashSet`, or interior-mutable static/global state (`Atomic*`, `Mutex`, `RwLock`, `OnceLock`, `LazyLock`, `UnsafeCell`, `Cell`, `RefCell`, `thread_local!`).
     3. **Binary Disassembly Audit (`cargo xtask check-zero-fp-obj` via multi-target `llvm-objdump -d`)**: Uses `llvm-objdump -d` (from `rustup`'s `llvm-tools-preview` sysroot or Android NDK — never host-only x86 GNU `objdump`, which cannot disassemble `aarch64` objects!) to inspect compiled `.o` object members inside `libcore_sim*.rlib` on BOTH `x86_64-unknown-linux-gnu` and `aarch64-linux-android`, proving **`> 0` disassembled instructions** and **`0` scalar or vector floating-point arithmetic/conversion/comparison instructions** within `core_sim` symbols — strictly banning `x86_64` x87/SSE/AVX float ops (`fadd*`, `fsub*`, `fmul*`, `fdiv*`, `fsqrt*`, `fcom*`, `fucom*`, `fld*`, `fst*`, `v?add(ss|sd|ps|pd)`, `v?sub(ss|sd|ps|pd)`, `v?mul(ss|sd|ps|pd)`, `v?div(ss|sd|ps|pd)`, `v?sqrt(ss|sd|ps|pd)`, `v?min(ss|sd|ps|pd)`, `v?max(ss|sd|ps|pd)`, `v?u?comi(ss|sd)`, `v?cmp(ss|sd|ps|pd)`, `v?cvtsi2s(s|d)`, `v?cvtt?s(s|d)2si`, `v?cvts(s|d)2s(d|s)`, `v?cvtps2pd`, `v?cvtpd2ps`, `v?cvtdq2p(s|d)`, `v?cvttp(s|d)2dq`, `v?fmadd*`, `v?fmsub*`, `v?round*`) and `aarch64` FP/NEON float ops (`fadd`, `fsub`, `fmul`, `fdiv`, `fsqrt`, `fmadd`, `fmsub`, `fnmadd`, `fnmsub`, `fnmul`, `fneg`, `fabs`, `fmin*`, `fmax*`, `fcmp*`, `fccmp*`, `fcsel`, `fcvt*`, `scvtf`, `ucvtf`, `frint*`, `frecpe`, `frsqrte`) while accurately permitting pure integer/byte block-copy instructions (`movups`/`movaps`/`movdqu`/`movdqa`/`xorps`/`pxor` on `x86_64` and `movi`/`ldp`/`stp` on `aarch64`) emitted by LLVM for integer struct `memcpy`/`memset`.
   - Use `Xoshiro256StarStar` PRNG and `EntityId`-sorted dense Sparse-Sets (`alloc::collections::BTreeMap`/`BTreeSet` when ordered maps/sets are needed).
   - **`LazyFlowField` Stateless Cache Invariant**: Flow-field vectors are strictly a pure deterministic function of **`(DestinationTile, PassabilityMask, ClearanceTier, ChunkTerrainVersion)`** (using octile integer step costs `1000` cardinal / `1414` diagonal + a `1`-unit parent-step heading-change tie-break epsilon inside wave integration and `cost[neighbor] + step_cost` vector extraction, preventing open-ground zig-zag stair-stepping without referencing per-unit state) with zero history or PRNG usage—preventing cross-domain corruption and guaranteeing bit-identical hashes across warm caches and snapshot reloads.
   - All simulation JSON files under `data/` contain **pure integers only** (`_bps` where `10000 = 1.00x`, `_cm`, `_cm_per_sec`, `_ticks`, `_px`, `_cdeg`), enforced by `cargo xtask validate-ruleset` in CI and `crates/core_sim/src/data/pure_int_json.rs` at parse time.
   - **Mandatory In-Memory Falsification Probes (`--self-test`)**: `cargo xtask check-determinism --self-test`, `cargo xtask check-architecture --self-test`, and `cargo xtask validate-ruleset --self-test` MUST each execute in-memory negative synthetic violation suites (injecting `f32`/`f64`, float literal `1.5`, `usize` struct field, `HashMap`, `AtomicU64`/`OnceLock`, decimal/scientific JSON tokens, forbidden `core_sim` or `lz4_flex` `"alloc"`/`"std"` feature-unified or `openssl`/`ring`/`cc` Cargo dependencies, shader `INSTANCE_COLOR`, `ImmediateMesh`, `addons/pixelfx`, `Universal-LPC` / `CC-BY-SA` / `GPL` asset or JS markers, `FORMAT_RGBA16UI`, mid-match `multimesh_allocate_data`, Compose/WebView substitute dirs, and dangling entity/socket IDs) and fail immediately if any synthetic violation is NOT deterministically rejected.
3. **Zero-Allocation Viewer-Filtered Render Bridge (`extract_render_state` + `CountingAllocator`)**:
   - `sim_bridge_gdext` NEVER holds raw pointers into `core_sim` ECS internals. Instead, it pre-allocates two fixed-capacity `RenderFrameArena` buffers (`prev_frame`, `curr_frame`) **once at match start**, swaps them in `O(1)` via `core::mem::swap` every sim tick, and calls `SimulationWorld::extract_render_state(viewer_slot, &mut curr_buf, inspected_entity_id)` with **Zero Heap Allocation per Tick (`0` `alloc`/`realloc` calls proven via `#[global_allocator] CountingAllocator` in `crates/core_sim/tests/`)** across all **`10` fixed-capacity slices** (`entities`, `projectiles`, `radar_blips`, `fow_r8_grid`, `vfx_events`, `audio_events`, `production_queues`, `tactical_pings`, `waypoint_segments`, `rally_points`), `hud`, and `scenario_hud`.
   - Filtering occurs inside `core_sim` against `viewer_slot`'s `SensorGrid4Hz` & `PerPlayerGhostMap`, making visual Fog-of-War leaks structurally impossible.
4. **Shared `TilePacked4B` Binary Terrain Contract & `TerrainGrid` Side-Tables**:
   - Every map tile is packed into exactly **`4` bytes (`TilePacked4B`, `#[repr(C)]`)** shared bit-for-bit between `crates/core_sim/src/pathfinding/terrain_grid.rs` and Godot's chunk terrain/water/bridge/flood generator (encoding elevation, passability, ramp/bridge orientation in `biome_slope`, clamped visual flood step, and bridge ID).
   - `TerrainGrid` pairs `TilePacked4B` with deterministic runtime side-tables (serialized/rebuilt in `Lz4Snapshot` with pre-allocated BFS scratch buffers for `0` mid-tick heap allocations): **per-domain clearance grids** (`Ground`, `Naval`, `Amphibious`), **per-domain connected-component island IDs (`domain_island_id`: `island_ground[w*h]`, `island_naval[w*h]`, `island_amphib[w*h]` as `u16`, `0 = impassable`, sharing the exact non-corner-cutting step adjacency of `LazyFlowField`/`ChunkedHpaStar`)** coalesced via `dirty_domain_mask: u8` (`<= 1` rebuild per affected domain per tick, skipping open-field footprints whose `1`-tile perimeter ring remains locally connected in `O(perimeter)`) for **`O(1)` unreachable-island rejection** + bounded radial fallback (`r <= 8` tiles), **dual-layer `BridgeSpanRecord[16]`** (separate `deck_elevation` vs `water_elevation` underneath, axis `N-S/E-W`, deck vs under-water passability), and **multi-dam `u16 flood_wave_step[w*h]`** + `DamBreachState[4]` eliminating 4-bit flood-step overflow on large/multi-dam maps.
5. **SAGE-Style Composable `Trait/Module` Architecture (Zero Hardcoded Faction Switches)**:
   - Zero hardcoded faction `enum`/`match` anywhere in `core_sim`, `AI`, or `HUD`. Every unique faction mechanic (`Helion` beam cascade, `Arc-Rail` chain jump, `Breacher` self-detonation, `Chameleon` cloak, `Fireport`, `Salvage`, `TBM Tunnel`, `RadarSpoof`, `HoloDecoy`, `SubterraneanBurrow`, `DroneBaySpawner`, `SweepingBeam`, `StaggeredSalvo`, `SpawnLoiterers`, `CyberOverride`) is implemented as a faction-agnostic Rust `Trait` handler in `TraitRegistry` configured solely via pure-integer JSON fields.
6. **Zero Per-Unit / Per-VFX Scene Nodes & Match-Scoped Per-Atlas 2.5D Pixel `MultiMesh` Buckets**:
   - Never instantiate `Node3D`, `Node2D`, or `PhysicsServer3D` bodies for units, projectiles, VFX, or debris (and never include runtime `addons/pixelfx*`, `PixelFx2D`, or `PixelFxParticles2D` inside `godot_client/`).
   - Units, turrets, buildings, neutral/sub-entities, projectiles, and 3-bucket combat VFX render inside `Node3D` via **camera-aligned/orthographic `MultiMesh` horizontally split 2-row (`6`-vertex, `4`-triangle) pixel sprite meshes** whose middle seam sits at the ground-contact pivot (`y_local_m == 0.0`) using a **`FORMAT_RGBA8` 2-texel `FrameRect LUT`** (`2048×2` lossless `ImageTexture` = `16 KiB`/atlas), with piecewise orthographic view-ray depth offset and true hardware **`Z-Buffer` depth testing** against 3D heightfield terrain, bridges, and flood water.
   - **Match-Scoped & Map-Scoped Atlas Bucketing (`1` `MultiMesh` per Loaded Atlas Pass — Mirror/4v4 Safe Capacities)**: Every `MultiMeshInstance3D` binds `1` loaded atlas with generous pre-allocated instance pools preventing silent unit/VFX drop in `4v4` mirror matches (`{faction}_units_atlas`: Hull/Infantry pass `2048` incl. `1..5` squad expansion + Z-biased Turret pass `600`; `{faction}_buildings_atlas`: `256`; map-scoped `{faction}_naval_atlas`: `256`; `map_neutral_props_atlas`: `384`; `Projectiles`: `384`; plus `3` shared `vfx_flipbook_atlas` buckets in `M09b` — `Additive Pixel VFX` `512`, `Alpha Cosmetic` `512`, `Persistent Tactical Zones` `128`; total instance buffers `< 1.3 MiB` VRAM). **All Amphibious units (`#18`) reside in `{faction}_units_atlas` (NOT `*_naval_atlas`)** so they still render on dry maps. **Unused factions in `1v1` and all `*_naval_atlas` packs on dry maps are NEVER loaded into VRAM.** Zero mid-match reallocations; update `visible_instance_count` and `visible = (count > 0)`.
7. **2-Layer Automated MagicaVoxel (`.vox`) Orthographic Raycaster & Pixel-Atlas Pipeline (`AssetManifest` + `10` Entity Atlases + `vfx_flipbook_atlas`)**:
   - Layer 1 (`M03b`, Code-Ready Day-1 Miniaturized Voxel Raycaster): Rust `GreyboxPixelAtlasFactory` (in `crates/sim_bridge_gdext`, zero `unsafe`) applies a **miniaturized deterministic orthographic micro-voxel raycaster** (`30.00°` Pitch, `45.00°` Azimuth, locked to the sole canonical **`48×24 px` `2:1` tile diamond**, `S = 16 / √2 ≈ 11.3137 px/m`, `24 px` integer elevation tier) over separated `hull` & `turret` procedural voxel-block silhouettes AND a miniaturized **`5`-slot modular micro-voxel paper-doll (`headgear_optics`, `torso_armor`, `legs_boots`, `backpack_kit`, `weapon_prop` around `[0, 0, 0]`) + shared `6`-part pure-integer (`_cdeg`/`_vox`) articulated `128`-frame pose rig** (`0` `RGBA16F VAT`, `0` `Universal-LPC` assets/JS) to generate Day-1 multi-angle (`16/32`-dir + `-15° barrel_droop` frame, unclipped `24×24` `8`-dir × `4`-clip × `4`-frame infantry & heroes with `>= 1px` transparent perimeter margin, `32×32` UAV/FPV/mines/crates, `48×48` light/amphib/`1×1` turret, `64×64` MBT/artillery/harvester/MCR/gunship/jet[`16×3` bank]/escort, `80×80` colossus/prototype/capital ship, and unclipped `1`-dir structures **`1×1 = 64×64`, `2×2 = 112×112`, `3×3 = 160×144`, `4×4 & 4×2 = 208×192` px**) `Diffuse` (`1px #12161E` outline) + `3×3×3 View-Space Bevel Normal` + `Lossless RGBA8 Mask` (`R=TeamColor` from reserved indices `240..=247`, `G=Emissive`, `B=Metallic`, `A=3D Voxel AO`) + `2048×2 FORMAT_RGBA8 FrameRect LUT` (`mipmaps/generate=false`).
   - Layer 2 (`M09a`/`M09b`, Primary MagicaVoxel `.vox` Studio Factory + Clean-Room Modular Articulated Voxel Infantry/Hero Rig + Offline `pixelfx` VFX Flipbook Baker + Auxiliary `pixelforge-mcp` Path): `cargo xtask pixel-bake` (`crates/xtask`, `#![forbid(unsafe_code)]`, pure safe Rust + `image` crate) adopts the standard **MagicaVoxel (`.vox`) format (`ephtracy/voxel-model`, MIT: `SIZE` / `XYZI` / `RGBA` / `MATL` / `nTRN`-`nGRP`-`nSHP`, `https://github.com/ephtracy/voxel-model`)** as the **primary Tier-1 entity source** — reading `.vox` files from `assets_raw/voxels/` OR deterministically generating 100% original-IP `.vox` models for `ATC`/`VID`/`HFS`/Neutral archetypes (`0` external demo `.vox` models shipped, and **strictly `0` `Universal-LPC` sprites, JS code, or `GPL`/`CC-BY-SA`/`OGA-BY` assets!**) at **`1 Voxel = 10 cm`** (`30×30` voxels/tile, separated `hull` & `turret` nodes for vehicles/structures, **`5`-slot Modular Voxel Paper-Doll assembly + Shared `6`-Part Pure-Integer Articulated `128`-Frame Pose Rig** for all `18` infantry & Commando Hero archetypes in unclipped `24×24 px` frames with `>= 1px` transparent margin, and Entity-Center `[0, 0, 0]` sockets cross-validated `100%` against `data/sockets_m02_tables.json` from `M02a`) — integrates **`winkidney/pixelfx-godot` (`MIT`, `https://github.com/winkidney/pixelfx-godot`)** strictly as an **offline VFX flipbook source (`assets_raw/vfx_sheets/` dual `color` + `light` buffers or deterministic Rust synthesis -> `vfx_flipbook_atlas` `<= 2048×2048`, `<= 4.02 MiB` VRAM; ZERO runtime `addons/pixelfx`, `PixelFx2D`, or `PixelFxParticles2D` inside `godot_client/`!)**, and keeps **`pixelforge-mcp`** (`assets_raw/sprites/`) as an **auxiliary path** for `2D` HUD/Codex icons, seamless `64×64` terrain tilesets (`forge_tileset`), and optional 2D sprite overrides. Its deterministic orthographic voxel raycaster (`30.00°` Pitch, `45.00°` Azimuth, `48×24 px` tile) renders all `16/32` angles + `-15° barrel_droop` + `128`-frame infantry/hero pose sheets and shelf-packs all `149` canonical entities (`2 px` padding) into **`10` logical entity atlases** (plus the shared `vfx_flipbook_atlas`) with **`mipmaps/generate=false`** mandatory on every atlas: `Diffuse` (`1px` tactically tinted dark silhouette outline derived per-pixel from the adjacent solid voxel at ~25–31% luminance with slight cool bias, binary alpha), `View-Space Bevel Normal` (`3×3×3` smoothing, `BC5`/`EAC_RG`-compatible), and `vfx_flipbook_atlas` import via Godot `res://` VRAM compression (**`ASTC 4×4` + `ETC2` for Mobile AND `S3TC/BPTC` for Desktop** — never ASTC-only `.ktx2` paths!), while `Mask` (`R=TeamColor, G=Emissive, B=Metallic, A=3D Voxel AO`) and `2048×2 FORMAT_RGBA8 FrameRect LUT` remain **lossless `RGBA8`** so `Emissive` never bleeds into `TeamColor` across `4×4` compression blocks!

---

## 2. ORIGINAL IP, REFERENCE HARDWARE, PAD BUDGET & VERIFIED STAT ANCHORS

### Original IP Factions (`v1.0` Launch + `v1.1` Hook)
- **`ATC` — Aegis Tactical Coalition**: High-tech precision, cascading `Helion Beam` optics, `Shroud Projector Dome`, laser `CIWS`, `High-Alt` air-drops, naval UCAV carriers. *Weakness*: highest unit cost, fragile hulls, high power reliance, vulnerable to drone saturation.
- **`VID` — Vanguard Iron Directorate**: Heavy glacis frontal armor, twin-cannon `Goliath Colossus`, `Arc-Rail` chained bolts, thermobaric siege, `Bastion Reactive Curtain`, slow `Low-Alt` `Korsar` Air-Cruiser. *Weakness*: slow redeployment, rear flanks, top-attack ATGMs, `EW`.
- **`HFS` — Horizon Frontier Syndicate**: High-mobility multinational frontier PMC, forward-drilled subterranean **TBM Tunnels**, loitering `FPV` swarms, **Unmanned Remote Breaching Rovers** (*zero human suicide units*), battlefield `Salvage` upgrades, `Chameleon Plating` ambushes, `EW` spoofing. *Weakness*: light hulls, weak head-on T3 slugfest, weak `High-Alt` air superiority.
- **`v1.1` Hook (`Nexus Autonomous Collective`)**: Unmanned robotics, temporary `CyberOverride`, nanite self-repair; countered by `EMP/EW` — loads purely via JSON + PAD pack.

### Reference Android Hardware Targets & Budgets
- **Render Budgets (`2.5D Orthographic`)**:
  - **Mid Tier (`3–4 GB RAM`, `Vulkan 1.1+` or `GLES3`)**: Locked **`60 FPS`**, **`<= 140` Draw Calls**, **`< 256 MB` VRAM**.
  - **High Tier (`8 GB+ RAM`)**: Locked **`60 FPS`**, **`<= 180` Draw Calls**, **`< 384 MB` VRAM**.
- **Renderer Compatibility (`Vulkan Mobile` Primary + `GLES3` Fallback, `>= 60`-Frame Visual Receipts & Structural Parity CI Gate)**: Default renderer is `Vulkan Mobile` (`rendering/renderer/rendering_method="mobile"` and `rendering/renderer/rendering_method.mobile="mobile"`). Enable Godot `4.4.1`'s automatic fallback to `gl_compatibility` (`OpenGL ES 3.0`) via **`rendering/rendering_device/fallback_to_opengl3=true`** so budget devices without Vulkan 1.1+ (including local Android emulators where `ro.hardware.vulkan.version` is absent) and older GPUs boot and play reliably without shader crashes. Automated shader & GPU render gates (`godot_client/tests/run_smoke_test.gd` and `M09c` stress harnesses) MUST execute under **`xvfb-run -a`** with **`--audio-driver Dummy`** (preventing ALSA `ERR_CANT_OPEN` errors on headless Linux hosts) using Mesa software Vulkan **`lavapipe`** (`--rendering-method mobile`, NO `--headless`) and Mesa software OpenGL **`llvmpipe`** (`LIBGL_ALWAYS_SOFTWARE=1`, `--rendering-driver opengl3 --rendering-method gl_compatibility`, NO `--headless`):
  - **Viewport Capture & Structured Visual Receipt (`target/smoke_reports/{vulkan_mobile,gles3}_receipt.json`)**: After clearing stale `target/smoke_reports/` artifacts before Pass 1, under BOTH `lavapipe` (`Vulkan Mobile`) and `llvmpipe` (`GLES3`, invoked with `-- --require-backend-parity` via `OS.get_cmdline_user_args()` while detecting the active backend via **`RenderingServer.get_current_rendering_method()`** [`"mobile"` -> `vulkan_mobile` vs `"gl_compatibility"` -> `gles3`, since Godot strips engine flags from `OS.get_cmdline_args()`!] so missing or `(seed, sim_tick)`-mismatched `vulkan_mobile_receipt.json` fails immediately rather than skipping parity), `run_smoke_test.gd` (`extends SceneTree`, always pairing `quit(non_zero); return`) steps a deterministic match (`seed`, scripted commands, locked `sim_tick` & camera transform at capture), forces `RenderingServer.viewport_set_update_mode(root.get_viewport_rid(), RenderingServer.VIEWPORT_UPDATE_ALWAYS)` and waits for **`>= 60` real rendered GPU frames** (`await RenderingServer.frame_post_draw`), reads the rendered framebuffer via **`root.get_viewport().get_texture().get_image()`** (or `scene_root.get_viewport().get_texture().get_image()`) and immediately normalizes it via **`img.convert(Image.FORMAT_RGBA8)`** (required because `Godot 4.4.1` `Vulkan Mobile` returns `FORMAT_RGB8` [`3 B/px`] whereas `GLES3` returns `FORMAT_RGBA8` [`4 B/px`]!), saves the PNG (`target/smoke_reports/{vulkan_mobile,gles3}_frame.png`, resolved to workspace-root `target/smoke_reports/` via `ProjectSettings.globalize_path("res://").path_join("../target/smoke_reports").simplify_path()`) and structured JSON receipt (`target/smoke_reports/{vulkan_mobile,gles3}_receipt.json`), and asserts: (1) PNG/RGBA8 image **`SHA-256`** digest, (2) **non-empty, non-black, non-monotone visual diversity** (non-zero luminance span/variance and `>= 3` distinct quantized color buckets independently verified across `Terrain`, `Units`, and `HUD` ROIs), (3) live `RenderingServer` **`Draw Calls > 0 && <= 140`** and **`VRAM > 0 && < 256 MiB`**, (4) deterministic `64`-bit **`SplitSubHashes`** serialized as **`16`-char lowercase hex strings (`"0x{:016x}"`)** via `IronHorizonSimBridge::get_split_sub_hashes_hex()` (preventing `JSON.parse_string` `f64` truncation above `2^53`, plus optional `dump_dev_frame_inspection_json` telemetry when built with `--features dev_inspector`), (5) **`Vulkan Mobile` ↔ `GLES3` structural visual parity** at the identical `(seed, sim_tick)` (`SplitSubHashes` hex bit-identity + bounded per-ROI normalized pixel **`MAE <= 0.08`** & `8×8` downsampled block Pearson correlation **`>= 0.92`** — accommodating `Godot 4.4.1` `Forward Mobile` Linear-to-sRGB vs `Compatibility` sRGB lighting [`MAE ≈ 0.015–0.03`] and `ASTC/BPTC` vs `ETC2/S3TC` LSB rounding while failing hard on `FP16 INSTANCE_CUSTOM` overflow, `Δz_view` terrain/building depth clipping, or `BC5`/`EAC_RG` `NORMAL` Z-flips), and (6) **Falsification Probe (`IRON_HORIZON_SMOKE_FALSIFY=1`)** proving `run_smoke_test.gd` deterministically exits non-zero (`exit != 0`) when the scene or parity check is corrupted.
  - **Strict Anti-Fabrication / Blocked-Gate Rule**: Substituting a required GPU/pixel/parity check with a mocked pass or silently treating a `--headless` Dummy run as passing is **strictly forbidden**; if Xvfb/Mesa is absent, any GPU visual gate MUST be explicitly reported as **`BLOCKED` / `UNVERIFIED`** and NEVER counted as `PASSED`.
- **Simulation Tick Budget (`600` active entities)**:
  - **Local Reference Benchmark (`x86_64`)**: `<= 1.2 ms` (non-flaky local perf gate) and **`<= 2.5 ms`** on Mid-Tier Android (`Snapdragon 778G`).
  - **Shared Cloud CI Gate (GitHub Actions)**: `<= 3.0 ms` safety ceiling + strict **`0` heap allocations** (`CountingAllocator`) and bit-exact `SplitSubHashes` determinism (prevents flaky CI on noisy virtualized runners); `MaxCatchUpTicksPerFrame = 3` normal / `8` reconnect catch-up.
- **Thermal + `p95` Governor**: Polls `IronHorizonAndroidPlugin.getCurrentThermalStatus()` (`SDK_INT >= 29`, automatic `p95` frame-time fallback on Desktop/API 26–28) with `5s` step-down / `15s` step-up hysteresis scaling cosmetic pixel VFX, debris, dynamic explosion lights, and 3D terrain/water pass cost while preserving crisp `Nearest-Neighbor` unit readability and `Persistent Tactical Zones`.

### Google Play Asset Delivery (`PAD`) Storage Budget (`<= 940 MB`, 100% Offline Ready)
- **External `.pck` Split Architecture (`Base <= 160 MB`)**: To stay strictly below the `160 MB` Base `.aab` cap, `godot_client/export_presets.cfg` excludes `res://assets_baked/pixel_packs/*` and `res://assets_baked/audio_packs/*` from `main.pck`. Instead, `cargo xtask pack-pad` and `scripts/build_android_pad.sh` export **`pixel_pack.pck`** (into `pad_pixel_pack/src/main/assets/`) and **`audio_pack.pck`** (into `pad_audio_pack/src/main/assets/`) as external Godot resource packs loaded at boot via **`ProjectSettings.load_resource_pack(...)`** from the Android `AssetPackManager` install-time asset path (or local `res://`/`user://` fallback on Desktop & direct `.apk`).
- **Android 16KB ELF via `cargo-ndk` & Gradle/JDK Policy**: `crates/sim_bridge_gdext` MUST cross-compile via **`cargo-ndk`** (`NDK r28b+`, `minSdk 26`) for `aarch64-linux-android` (and optional `x86_64-linux-android` for local emulators) passing **`RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"`**, verified via `llvm-readelf -l` (`PT_LOAD Align >= 0x4000` on all `libsim_bridge_gdext*.so`) AND `llvm-readelf -d` (**zero `NEEDED` dependency on `libc++_shared.so`** — completely eliminating C++ STL ABI collisions with stock Godot `4.4.1-stable`!). Local dev `.apk` builds may use stock Godot `4.4.1-stable` template with **JDK 17** (`/usr/lib/jvm/java-17-openjdk-amd64`), emitting a clear non-fatal warning if stock `libgodot_android.so` is `0x1000`-aligned; final Play Store `.aab` releases MUST either build a custom 16KB-aligned `libgodot_android.so` template via `SCons` (`NDK r28b+`) or upgrade to an official 16KB Godot release template, AND upgrade the Gradle Override to **Gradle `8.11.1+` / AGP `8.9+`** (supporting `compileSdk 36`, JDK 21, and 16KB `zipalign`). `android_plugin_kotlin` MUST declare the Godot plugin library as **`compileOnly`**.

| Delivery Module | Hard Cap | Contents & Compression |
| :--- | :-: | :--- |
| **Base `.aab` Module (`<=200 MB` Play Cap)** | **`160 MB`** | `Godot 4.4.1-stable` `arm64-v8a` runtime (custom 16KB `SCons` `libgodot_android.so` or official 16KB template for Play Store) + `libsim_bridge_gdext.so` (`cargo-ndk`, `16KB` ELF, `0` `libc++_shared.so`) + Kotlin `.aar` (`compileOnly` Godot) + `main.pck` (shaders, pure-int JSONs, `GreyboxPixelAtlasFactory`, UI/SDF atlases; excludes `assets_baked/{pixel,audio}_packs/*`) |
| **Install-Time Pack: `pad_pixel_pack/` (`pixel_pack.pck`)** | **`220 MB`** | External `pixel_pack.pck` (`ProjectSettings.load_resource_pack`) holding pre-rendered `Diffuse + Normal + Lossless Mask + FrameRect LUT` Pixel Atlases (`87` unit defs: `15` vehicle/air `"extends"` variants reusing parent hull atlases + turret/trim swap & `3` infantry `"extends"` variants inheriting parent base `.vox` paper-doll slots + kit/weapon swap; `48` faction structures [`45` buildable + `3` HQs]; `14` neutral/sub-entities), `4` pixel-textured 3D biomes, bridges/dams, and shared **`vfx_flipbook_atlas`** (`<= 2048×2048` + `2048×2 FORMAT_RGBA8 FrameRect LUT` baked offline from `winkidney/pixelfx-godot` MIT dual `color`+`light` sheets / deterministic Rust synthesis; `mipmaps/generate=false`, `ASTC 4×4 + ETC2` mobile / `S3TC+BPTC` desktop) |
| **Install-Time Pack: `pad_audio_pack/` (`audio_pack.pck`)** | **`260 MB`** | External `audio_pack.pck` (`ProjectSettings.load_resource_pack`) holding `Opus 48 kHz 64–96 kbps` voice (`3` TAC-COMs, `9` Sub-Commanders, units), `3` adaptive faction music suites (`Ogg Vorbis 160 kbps`), `IMA-ADPCM/PCM` combat SFX (with `< 1 MB` `pixelfx` MIT-informed procedural `PCM` fallback in base runtime) |
| **Fast-Follow / On-Demand Packs (`v1.1+`)** | **`300 MB`** | Reserved for `Nexus` 4th Faction & future expansion biome/campaign packs |
| **Total Allocated (`v1.0` Install `~520–620 MB`)** | **`<= 940 MB`** | **Verified in `M04`, `M09`, and `M10` `bundletool` gates (`Base <= 160 MB`, `install-time <= 500 MB`)** |

### Mathematically Verified Economy & Stat Anchors (`20t = 1.0s`, `1 Tile = 3.0m`)
- **Economy**: Start `$5,000` Ranked (`$5k/$10k/$20k/$50k` Custom; `0%` Tribute). Harvester carries `$600`/trip (`80t` gather + transit ≈ `252t = 12.6s` -> `~$47.5/s` per harvester, `~$95/s` for `2` saturated harvesters on `Home`; `+25%` on `Contested Rich`).
- **Supply Nodes**: `Home = $36,000` (`~6.3 min` depletion at `$95/s`; `1.75x` Epic = `$63,000`), `Natural = $30,000`, `Contested Rich = $45,000`. Capturable `Tech Oil Derrick = $20/s`; `Late-Game Secondary Economy` (`Max 3`/player, `Structure_Light`) = `$25/s` (`-50%` on `Low Power`, `-60%` on `Total Blackout`).
- **Core Reference Baselines** (`±15%` faction variance):
  - `Line Rifle Squad [5]`: `$250`, `100t`, `300 HP`, `30 DPS` (`SmallArms_MG`), Range `6t` (`18m`), Speed `4.5 m/s`.
  - `ATGM/MANPADS Squad [4]`: `$400`, `140t`, `240 HP`, `36 DPS` (`ATGM_TopAttack` -> `~56 DPS` vs `Heavy_Armor`, `12.8s` TTK vs solo MBT) / `38 DPS` (`Flak_SAM_AA`), Range `8t` (`24m`), Speed `4.2 m/s`.
  - `Recon / EW Rover`: `$550`, `160t`, `340 HP`, `32 DPS` (`AutoCannon_CIWS`), Range `7t` (`21m`), Speed `13.5 m/s`.
  - `Main Battle Tank (MBT)`: `$1,100`, `220t`, `720 HP`, `64 DPS` (`128` dmg / `40t` `AT_Kinetic_AP`, `1.5m` splash), Range `9t` (`27m`), Speed `9.0 m/s`.
  - `Mobile SAM / EMCON`: `$950`, `200t`, `420 HP`, `75 AA DPS` (`Flak_SAM_AA`), Range `14t` (`42m`), Speed `8.4 m/s`.
  - `Siege Artillery / MLRS`: `$1,350`, `260t`, `380 HP`, `85 DPS` (`Artillery_HE_Siege`, `ClearsCover`), Range **`20t` (`60m`)**, Speed `6.6 m/s`.
  - `Tier-3 Modular Colossus`: `$2,400`, `440t`, `1,950 HP`, `145 DPS`, Range `11t` (`33m`), Speed `5.4 m/s`.
  - `Attack Gunship (Low-Alt)`: `$1,300`, `260t`, `520 HP`, `68 DPS`, Range `10t` (`30m`), Speed `15.0 m/s`.
  - `Strike Jet (High-Alt)`: `$1,500`, `300t`, `440 HP`, Burst `420` dmg (`Ammo = 2` -> `Auto-RTB`), Speed `27.0 m/s`.
  - `Command HQ (from MCR)`: `$2,500` replacement `MCR`, `3,500 HP`, `build_radius = 12t`. `Power Plant`: `$600`, `900 HP`, `+100` Power (`+135` `Overcharge`). `Refinery`: `$1,800` (incl. `1` free Harvester), `1,500 HP`, `build_radius = 5t`. `War Factory`: `$2,000`, `2,400 HP`, `build_radius = 5t`. `Base Turret`: `$750-$950`, `1,150 HP`, Range `10-11t`. `Superweapon`: `$4,500`, `3,200 HP`, Power `-150`, Countdown `240s` (`4,800t`).

---

## 3. `2.5D` ORTHOGRAPHIC PIXEL RENDERING, `10`-ATLAS BUDGET, NORMAL LIGHTING, VFX & `PROTECTED <=24CH` AUDIO ENGINE

1. **Unified `2:1` Dimetric Pixel-Scale Standard, `10`-Atlas Layout & `FORMAT_RGBA8` `FrameRect LUT` Shader**:
   - **Locked True `2:1` Dimetric Orthographic Camera (`45.00°` azimuth / `4500 cdeg`, `30.00°` pitch / `3000 cdeg`)** inside `Node3D` — producing razor-sharp `2px:1px` pixel-art diagonals (unlike `35.264°` `1.732:1` which stair-steps diagonals!), with smooth quantized zoom (`0.75x` Tactical Close, `1.0x` Standard Pixel-Crisp, `1.5x` Wide, `Strategic Zoom` transitioning cleanly to `MultiMesh` NATO Tactical Icons `100%/125%`) and optional `90°` discrete snap-rotation (rotating 3D terrain and selecting camera-relative `16/8`-dir unit sprites while `1`-dir buildings remain camera-facing billboards — **zero `4`-dir building bloat in `buildings_atlas (2048×1024)`**).
   - **Sole Canonical Tile Diamond & Integer-Pixel Vertical Step (`Tile = 48×24 px`, `S = 16 / √2 ≈ 11.3137 px/m`, `Nearest-Neighbor`, Zero Mixels)**:
     - **`48×24 px` is the sole canonical tile diamond** (`64×32 Optional HD` removed). A `3.0m × 3.0m` tile rotated `45°` has horizontal diagonal `3√2 m`, yielding effective orthographic projection scale **`S = 48 / (3√2) = 16 / √2 ≈ 11.3137 px/m`** (`1 screen px = √2 / 16 m` on camera-aligned quads).
     - **Integer-Pixel Elevation Step (`24 px` / Tier)**: Because raw `3.0m * cos(30°) * S = 29.394 px` would cause fractional-pixel shimmer, `sim_bridge_gdext` scales logical `core_sim` `Z` (`elevation_step_cm = 300`) to Godot `Y_g = (z_cm / 100.0) * (√6 / 3)` (`≈ 2.4495 m` per tier), projecting to **exactly `8 px / logical meter` = `24 px` exact integer height per elevation tier** (`Tier 0..3` = `0 / 24 / 48 / 72 px`; `Low-Alt 450 cm` = `+36 px`; `High-Alt 900 cm` = `+72 px`) — **100% grid-aligned with zero mixels**!
     - *Units & Sub-Entities*: Infantry & Commando Heroes `[24×24]` (`8` dirs × `4` clips [`Idle, Sprint, Fire, KneelProne`] × `4` frames = `128` unclipped frames with `>= 1px` transparent perimeter margin via the `5`-slot Modular Voxel Paper-Doll & Shared `6`-Part Articulated Pose Rig, **zero `RGBA16F VAT`**); UAV/FPV/Mines/Crates/Warheads `[32×32]`; Light Vehicles/Amphib/`1×1` Turrets `[48×48]`; MBT/Artillery/Harvester/MCR/Gunship/Strike Jet (`16` dirs × `3` roll-bank states `flat/left/right` driven by `RenderEntityPacked::roll_cdeg`)/Naval Escort `[64×64]`; Tier-3 Colossus/Exclusive Prototype/Capital Ship/Airborne Dropship `[80×80]`.
     - *Structures (Unclipped `1`-Dir `2:1` Footprint + Roof Height)*: `1×1 = [64×64]`, `2×2 = [112×112]`, `3×3 = [160×144]`, `4×4 & 4×2 = [208×192]` px (`1` canonical direction + `4` damage states + optional lightweight animated overlay quad; `16`-dir separated turret + `barrel_droop` frame on defensive turrets; fits `15` land structures + turrets into `2048×1024` at `~1.33 MiPx / 2.10 MiPx` with `u8` LUT sizes `<= 208 <= 255`).
   - **`10`-Atlas Shelf-Packing (`2 px` Padding), `mipmaps/generate=false` & Exact VRAM Budget**:
     - Logical atlases: `{atc,vid,hfs}_buildings_atlas` (`2048×1024`, `2 MiPx` each), `{atc,vid,hfs}_units_atlas` (`2048×2048`, `4 MiPx` each — **includes `#18` Amphibious Assault units so dry maps still render them!**), **Map-Scoped** `{atc,vid,hfs}_naval_atlas` (`2048×1024`, `2 MiPx` each, holding `#10` Shipyard + `#19/#20` strictly `Naval` ships, unloaded on dry maps), and `map_neutral_props_atlas` (`2048×1024`, `2 MiPx`). **Match-Scoped Faction Rule**: Only atlases for factions active in the match load into VRAM (`1v1` skips the 3rd faction entirely!).
     - **Mandatory `mipmaps/generate=false`, Dual Mobile+Desktop Compression & Lossless Mask**: Every pixel atlas MUST disable mipmaps (`mipmaps/generate=false`) to prevent atlas-edge bleed AND prevent `+33.3%` VRAM bloat. `Diffuse` and `Normal` import via Godot `res://` VRAM compression with BOTH **`rendering/textures/vram_compression/import_etc2_astc=true`** (`ASTC 4×4` on `Vulkan Mobile` + `ETC2` fallback on `GLES3`) AND **`rendering/textures/vram_compression/import_s3tc_bptc=true`** (`BPTC/S3TC` on Desktop — preventing uncompressed `312 MiB` desktop VRAM blowup!) at **`1 B/px`** each (`Diffuse = 1 B/px`, `Normal = 1 B/px`). `Mask` (`R=TeamColor, G=Emissive, B=Metallic, A=3D Voxel AO`) stays **lossless `RGBA8` (`4 B/px`)** to guarantee zero `4×4` block bleed between `Emissive` and `TeamColor` and preserve `1px` dark outlines.
     - **Exact Verified VRAM Accounting (`6 B/px` across `10` Entity Atlases [`Diffuse 1 + Normal 1 + Mask 4`] + `1` Shared `vfx_flipbook_atlas`, `0` mipmaps)**:
       - **Worst-Case All `10` Entity Atlases (`3` Factions + Naval = `26 MiPx`)**: `26 MiB (Diffuse) + 26 MiB (Normal) + 104 MiB (Lossless Mask) + 0.16 MiB (10×16 KiB LUTs = 160 KiB)` = **`156.16 MiB` (`~156.2 MiB`)**; plus **`vfx_flipbook_atlas` (`<= 2048×2048` = `<= 4 MiPx` at `1 B/px` `ASTC 4×4+ETC2` / `S3TC+BPTC` = `<= 4.00 MiB` + `16 KiB` [`0.016 MiB`] `2048×2 FORMAT_RGBA8 FrameRect LUT` = `<= 4.02 MiB` [`4.0156 MiB` exact])** -> **`160.17 MiB` (`<= 160.2 MiB`) combined**, leaving **`~95.8 MiB` (`~96 MiB`)** headroom under the `256 MiB` Mid-Tier cap for terrain splats, FoW, UI, and framebuffers!
       - **Typical `1v1` Dry Map (`2` Factions + Neutral = `14 MiPx`)**: **`84.08 MiB` (`84 MiB`)** entity atlases (**`<= 88.1 MiB`** incl. `vfx_flipbook_atlas`, `~167.9 MiB` headroom).
       - **Typical `1v1` Naval Map (`2` Factions + Naval + Neutral = `18 MiPx`)**: **`108.11 MiB` (`108 MiB`)** entity atlases (**`<= 112.1 MiB`** incl. `vfx_flipbook_atlas`, `~143.9 MiB` headroom).
   - **Shelf-Packed `FORMAT_RGBA8` 2-Texel `FrameRect LUT` (`2048×2` Lossless `ImageTexture` = `16 KiB`/Atlas)**:
     - Because `Godot 4.4.1` `Image` supports `FORMAT_RGBA8` (and not `RGBA16UI` on `GLES3`), mixed-size shelf-packed frames (`24×24` up to `208×192`) resolve UVs & pivots in `vertex()`/`fragment()` via `texelFetch(lut_tex, ivec2(frame_idx, row), 0)` (`int(round(c * 255.0))`):
       - `row = 0`: `(x_lo, x_hi, y_lo, y_hi)` -> `atlas_xy_px = ivec2(r + g * 256, b + a * 256)`.
       - `row = 1`: `(w_px, h_px, pivot_x + 128, pivot_y + 128)` -> `frame_wh_px = ivec2(r, g)`, `pivot_offset_px = ivec2(b - 128, a - 128)` (signed offset `[-128..+127]` px relative to frame center `(w_px/2, h_px/2)` locating the entity's ground-contact center `[0, 0, 0]`, or turret mount relative to hull center).
   - **2.5D Orthographic Depth-Offset Equation (Zero Lower-Half Terrain Clipping & Zero Building-Over-Unit Occlusion) & View-Space `NORMAL_MAP` Law**:
     - **Piecewise 2-Row Bent-Quad Depth-Offset Equation**: A center-anchored camera-facing quad tilts below flat terrain on its bottom half (`y_local_m < 0`) by `(-y_local_m) * cot(30°)` in view-Z, while shifting an entire large building quad forward by a constant front-tip radius would falsely occlude units/harvesters standing along its front apron and poke roofs through cliffs in front. Instead, each `MultiMesh` uses a **horizontally split 2-row (`6`-vertex, `4`-triangle) camera-facing mesh** whose middle seam sits at the entity's ground-contact pivot (`y_local_m == 0.0`, computed directly in `vertex()` from `FrameRect LUT` `frame_wh_px` & `pivot_offset_px` at `√2 / 16 m/px`), declaring **`render_mode skip_vertex_transform;`** and writing the shifted right-handed Godot view-space position directly to **`VERTEX = view_pos.xyz`** (`view_pos.z += Δz_view`, `+Z_view` toward camera — zero XY screen distortion under orthographic projection, accurate view-space `VERTEX` for `OmniLight3D` dynamic explosion light splashes, and 100% mobile TBDR Early-Z preserved!):
       - **`Δz_view = (y_local_m < 0.0 ? (-y_local_m) * cot(30°) : y_local_m * tan(30°)) + ground_eps + pass_bias`**
       - where `cot(30°) = √3 ≈ 1.7320508` hugs the flat ground plane on the lower apron (`y_local_m < 0`), `tan(30°) = 1/√3 ≈ 0.5773503` rises vertically straight up from entity center `[0, 0, 0]` on the upper body (`y_local_m > 0`), `ground_eps = 0.03 m` prevents flat-ground Z-fighting (`0.35 m` slope margin on ramp tiles via unit elevation interpolation), and `pass_bias = 0.0` (Hull/Building), `+0.04 m` (Turret), `+0.08 m` (Overlay). Because `VERTEX` is passed in view space under `skip_vertex_transform`, Godot's native projection matrix automatically handles BOTH Vulkan Reversed-Z `[1..0]` and GLES3 Standard-Z `[-1..1]` cleanly. (If any special prop overrides fragment `DEPTH` directly, it MUST map `#if CURRENT_RENDERER == RENDERER_COMPATIBILITY` -> `DEPTH = (clip.z / clip.w) * 0.5 + 0.5;` else `DEPTH = clip.z / clip.w;`.)
     - **`NORMAL_MAP` Coordinate Space with Camera Rotation (Compression-Safe Z Reconstruction)**: All baked sprite normal maps are authored directly in **camera-facing View Space (`+X` = camera right, `+Y` = camera up, `+Z >= 0` = toward camera)** aligned to the locked `30.00°` pitch view. In `fragment()`, the shader reconstructs `Z` analytically from `XY` (**`vec2 nxy = texture(normal_atlas, uv).xy * 2.0 - 1.0; NORMAL = normalize(vec3(nxy, sqrt(max(0.0, 1.0 - dot(nxy, nxy)))));`**) directly in Godot View Space — bypassing quad-UV tangent/binormal sign ambiguity AND staying 100% immune to Godot `res://` 2-channel RG normal compression (`BC5`/`EAC_RG`, where `.b == 0.0` would otherwise flip `.xyz * 2.0 - 1.0` to back-facing `z = -1.0`!). When the camera executes `90°` discrete snap-rotations, Godot's `VIEW_MATRIX` automatically transforms all scene sun/explosion/headlight light vectors into the rotated View Space while units select their new camera-relative sprite direction frame — maintaining 100% accurate dynamic lighting at every camera angle!
   - **Hull + Turret Separation, `varying flat highp vec4 v_custom;` & Exact FP16-Safe `11`-Bit `INSTANCE_CUSTOM` / `COLOR` Bit Layout**:
     - Turreted vehicles/defenses draw as `2` tightly Z-biased sprite meshes (`Hull` `16` dirs + `Turret` `16` or `32` dirs anchored via exact `pivot_offset_px` from `FrameRect LUT`).
     - **Mandatory `highp` Varying + `11`-Bit `[0..2047]` Channel Cap (`GLES3` `GL_HALF_FLOAT` `MultiMesh` Safety)**: Godot `4.4.1`'s `gl_compatibility` (`GLES3`) renderer stores `MultiMesh` `INSTANCE_CUSTOM` in **`FP16` (`11`-bit exact integer mantissa: integers strictly in `[0, 2048]` are bit-exact, whereas `2049` rounds to `2048` and `> 65504` overflows to `+Inf`!)**. Therefore `pixel_sprite_25d_lit.gdshader` MUST BOTH declare **`varying flat highp vec4 v_custom;`** (never default `mediump`!) AND pack EVERY `INSTANCE_CUSTOM` channel strictly as an **`11`-bit unsigned integer `[0..2047]`** (proven 100% bit-exact on BOTH `Vulkan Mobile` `FP32` and `GLES3` `FP16`!):
     - **Exact `INSTANCE_CUSTOM` (`highp vec4`, all 4 channels strictly in `0..2047`) Bit Layout**:
       - **`R` (`int(round(v_custom.r))`, `11`-bit `0..2047`)**: Exact `frame_idx` into `2048×2` `FORMAT_RGBA8` `FrameRect LUT`.
       - **`G` (`uint g = uint(round(v_custom.g))`, `11`-bit `0..2047`)**:
         - Bits `[0..4]` (`0..31`): `emissive_scale_u5` (`0` = `0%`, `11` = `50%` `LowPowerDim`, `23` = `100%` Normal, `31` = `135%` `Overcharge`; `scale = float(val) / 23.0`).
         - Bits `[5..8]` (`0..15`): `recoil_offset_px` (`0..15 px` quantized turret/barrel recoil kickback).
         - Bits `[9..10]` (`0..3`): `fx_aura_mode` (`0` = Normal, `1` = OverchargePulse, `2` = Buff/ShieldAura, `3` = TargetMarked).
       - **`B` (`uint b = uint(round(v_custom.b))`, `11`-bit `0..2047`)**:
         - Bits `[0..5]` (`0..63`): `stealth_alpha_u6` (`63` = `100%` opaque, `32` = `50%` `CloakedFriendly` `2×2`/`4×4` Bayer dither stipple against `ALPHA_SCISSOR_THRESHOLD`).
         - Bit `[6]`: `is_frozen_ghost` (`RenderEntityPacked::flags Bit0` -> desaturate/cool-tint & freeze `anim_frame` for Zero-FoW-Leak).
         - Bit `[7]`: `is_cloaked_friendly` (`RenderEntityPacked::flags Bit1` -> holo cyan-slate tint + Bayer stipple).
         - Bit `[8]`: `emp_disabled` (`RenderEntityPacked::flags Bit2` -> blue electric spark + dark emissive + `barrel_droop`).
         - Bit `[9]`: `low_power_dim` (`RenderEntityPacked::flags Bit3` -> `50%` emissive dim, NO barrel droop).
         - Bit `[10]`: `total_blackout_droop` (`RenderEntityPacked::flags Bit4` -> powered-down `barrel_droop` `-1500 cdeg` + dark emissive).
       - **`A` (`uint a = uint(round(v_custom.a))`, `11`-bit `0..2047`)**:
         - Bits `[0..7]` (`0..255`): `build_y_clip_u8` (`255` = `100%` complete / no clip; `0..254` = scaffold Y-clip progress `[0..1)` with `< 1 px` precision even on `192 px` buildings + animated construction scanline).
         - Bit `[8]`: `hit_flash` (`RenderEntityPacked::flags Bit6` -> brief white-hot impact flash).
         - Bits `[9..10]` (`0..3`): `damage_tier` (`0` = `>50%`, `1` = `25–50%`, `2` = `<25%` critical, `3` = rubble).
     - **`COLOR`** (Godot `4.4.1` spatial shader built-in populated by `MultiMesh` `use_colors = true` — note: Godot spatial shaders do NOT have an `INSTANCE_COLOR` identifier!): `RGB = Local TeamColor` (**Okabe-Ito** or High-Contrast) applied strictly via lossless `Mask.r`; `A = Damage tint / highlight weight`.
   - **Primary MagicaVoxel (`.vox`) Orthographic Raycaster Pipeline (`ephtracy/voxel-model` MIT Spec) & Auxiliary `pixelforge-mcp` Path**:
     - **Normative `.vox` Format Contract (`https://github.com/ephtracy/voxel-model`, MIT)**: `crates/xtask` (`#![forbid(unsafe_code)]`) implements a safe-Rust `.vox` RIFF reader/writer (`VOX ` magic, Little-Endian version `150`/`200`, root `MAIN`, `SIZE`, `XYZI` [`color_index` `1..=255`; `0` = empty], **`RGBA` [`palette[(color_index - 1) as usize]` across `RGBA[0..254]`]**, `MATL` [`_type`: `_diffuse`/`_metal`/`_emit`, `_metal`, `_emit`, `_flux`, `_rough`], and scene-graph hierarchy `nTRN` [`node_attributes` `_name`; `frame[0]` `DICT` strings `_t` `"dx dy dz"` defaulting to `"0 0 0"` and `_r` ASCII byte string defaulting to `"4"` identity (`row0=idx0`, `row1=idx1`, `row2=3-idx0-idx1`)] / `nGRP` / `nSHP`). `cargo xtask pixel-bake` reads artist `.vox` models under `assets_raw/voxels/` OR deterministically generates 100% original-IP `.vox` models programmatically for all `ATC` / `VID` / `HFS` / Neutral entities (**strictly ZERO bundling or copying of external demo/sample `.vox` models from `ephtracy/voxel-model`, AND strictly ZERO importing, copying, tracing, or bundling of any sprite PNGs, palettes, JS/HTML generator code, JSON definitions, or `GPL`/`CC-BY-SA`/`OGA-BY` licensed assets from `Universal-LPC` [`liberatedpixelcup`]!**).
     - **Canonical Voxel Scale, `nTRN` `floor(size / 2)` Centering, `hull`/`turret` Node Split & `[0, 0, 0]` Socket Parity**: Fixed scale **`1 Voxel = 10 cm`** (`30×30` voxels per `300 cm` logical tile, `30` voxels per `300 cm` elevation tier). Scene-graph root `[0, 0, 0]` is the **Entity Ground-Contact Footprint Center `[0, 0, 0]`** (`+X` = East `0 cdeg`, `+Y` = South Front Apron `+9000 cdeg`, `+Z` = Up; optional `vox_front_axis = "-Y"` flip in `bake_manifest.json` for external MagicaVoxel GUI exports). Per standard MagicaVoxel scene-graph semantics, each `nSHP` model `SIZE(sx, sy, sz)` centers at `floor(size / 2)` (**`world_vox = R * (local_xyz - floor(size / 2)) + _t`**, so a ground-resting `hull` leaf uses `_t = (0, 0, floor(sz / 2))`, while legacy v150 single-model `.vox` files without `nTRN` center via `(vx - sx / 2, vy - sy / 2, vz)`). Separated named **`hull`** and **`turret`** `nTRN` branches anchor turret yaw/pitch at **`pivot_vox * 10 == turret_pivot_cm`** (`pivot_vox == _t` on a parent `turret` group `nTRN -> nGRP`, or `pivot_vox == (tx, ty, tz - floor(sz / 2))` on a direct `nTRN -> nSHP`), plus `4` procedural voxel structural-damage/rubble states, with `100%` socket parity verified against `data/sockets_m02_tables.json`.
     - **Clean-Room Modular Voxel Paper-Doll Infantry & Commando Hero Rig (`5` Equipment Slots + Shared `6`-Part Pure-Integer `128`-Frame Pose Rig — `0` `RGBA16F VAT`, `0` `Universal-LPC` Assets/Code)**:
       - **5 Modular Voxel Paper-Doll Slots Centered on `[0, 0, 0]` (`crates/xtask/src/vox_pipeline/procedural_vox_gen.rs` in `M09a` & Miniaturized `GreyboxPixelAtlasFactory` in `M03b`)**: Re-interprets modular paper-doll character composition 100% clean-room in `#![forbid(unsafe_code)]` Rust over 3D `.vox` primitives (`1 Voxel = 10 cm`, multi-node `nTRN -> nGRP` scene graph with `6` named child `nTRN` parts, zero `Universal-LPC` sprites/JS/`GPL`/`CC-BY-SA` assets). Assembles all **`18` canonical infantry & Commando Hero archetypes** — `15` base (`#01` `Line Infantry` [`atc_sentinel_squad`, `vid_shock_guards`, `hfs_raider_cell`], `#02` `ATGM/MANPADS` [`atc_lancer_missile_squad`, `vid_anvil_heavy_at`, `hfs_viper_ambush_team`], `#03` `Combat Engineer` [`atc_field_sapper`, `vid_iron_pioneer`, `hfs_salvage_rigger`], `#04` `Stealth Infiltrator` [`atc_specter_agent`, `vid_cipher_saboteur`, `hfs_chameleon_operative`], `#05` `Commando Hero` [`atc_cmdr_solis`, `vid_marshal_volkov`, `hfs_zero_trace`]) PLUS the `3` Sub-Commander `"extends"` infantry variants (`atc_pathfinder_squad` extending `atc_sentinel_squad`, `vid_pyro_assault_guards` extending `vid_shock_guards`, `hfs_sapper_raider_cell` extending `hfs_raider_cell`: inheriting their `extends_visual_hull` parent's base `torso_armor` + `legs_boots` paper-doll slots while swapping `headgear_optics`, `backpack_kit`, and `weapon_prop` + trim, and emitting their **own** distinct `128`-frame `base_frame_idx` slice in `{faction}_units_atlas` — which `M03b`'s `AssetManifestLoader` MUST prefer whenever an entry defines its own `base_frame_idx` rather than aliasing the parent's frames, keeping `0` `sim_bridge_gdext` edits in `M09a`!) — around Entity Ground-Contact Center **`[0, 0, 0]`** from **`5` modular voxel slots**:
         1. **`headgear_optics`**: Faction-distinct military helmets, slit visors, NVG/recon optics, frontier hoods, & `MATL _emit` sensor lenses (`ATC` `#38BDF8` cyan composite visor; `VID` `#F97316` amber sloped iron assault helm; `HFS` `#EAB308` lime-amber tactical breather hood/goggles) + optional helmet trim in `240..=247`.
         2. **`torso_armor`**: Faction silhouette chest rig & pauldrons (`ATC` sleek ceramic-slate plates, `VID` broad reactive iron cuirass/gorget, `HFS` asymmetrical olive-ochre salvage vest) authored with **reserved `.vox` TeamColor palette indices `240..=247`** (`RGBA[239..=246]` -> `Mask.R = 255`, rendered as neutral shaded grayscale luminance in `Diffuse` to prevent `4×4` block-compression bleed).
         3. **`legs_boots`**: Articulated left/right leg & combat boot voxel pair (`leg_l`, `leg_r`) resting on `z_vox == 0` at `[0, 0, 0]` (`ATC` exo-greaves, `VID` heavy armored jackboots, `HFS` agile knee-pad gaiters).
         4. **`backpack_kit`**: Role- & hero-defining dorsal kit (`Line` compact ammo/comms pack; `ATGM/MANPADS` reload canister rack; `Engineer` servo-welder/bridge-repair rig; `Infiltrator` phase-cloak/EW spine; `Pathfinder` stationary-cloak recon sensor mast; `Pyro` twin pressurized thermobaric tanks; `Sapper` tunnel-breach demolition satchel; `Heroes`: `Solis` dorsal `Micro-SAM Pod` + orbital uplink, `Volkov` dorsal `Portable Arc-ATGM` + stim reactor, `Zero-Trace` phase-cloak capacitor + `EMP Breach Charge`).
         5. **`weapon_prop`**: Role- & hero-defining handheld weapon voxel assembly + integer `muzzle_vox` socket (`Helion`/assault/frontier rifles, `Pathfinder` marksman Helion carbine, counter-balanced over-the-shoulder `ATGM/MANPADS` launch tubes [`<= 8` voxels forward muzzle reach from `[0, 0, 0]` + rear exhaust bell so muzzles never clip!], plasma/repair cutters, suppressed carbines, `Pyro` thermobaric projectors, `Sapper` breach carbines + detonator, and Hero signature weapons `Precision Helion Carbine`, `Heavy Autocannon`, `Suppressed Flechette SMG`).
       - **Shared `6`-Part Pure-Integer Articulated Pose Rig (`128` Frames = `4` Clips × `4` Frames × `8` Directions, Locked LUT Stride & Per-Frame `[2..=21]×[2..=21]` Centering)**: Maps the `5` paper-doll slots (whether synthesized by `procedural_vox_gen.rs` or loaded from artist `.vox` `nTRN` nodes) onto **`6` rigid articulated `.vox` parts (`head` <- `headgear_optics`, `pelvis_torso` <- `torso_armor`, `leg_l` & `leg_r` <- `legs_boots`, `back_kit` <- `backpack_kit`, `arms_weapon` <- forearm grip + `weapon_prop`)**, each rotating strictly around its own deterministic rest **`joint_pivot_vox: [i16; 3]`** (`posed_vox = joint_pivot_vox + pose_delta_vox + R_pose(pitch_cdeg, roll_cdeg, yaw_cdeg) * (rest_vox - joint_pivot_vox)` evaluated via integer `sin`/`cos` LUT — zero float pose math, zero `RGBA16F VAT`, and zero `[0,0,0]` arm/leg detachment!) before yaw-rotating around `[0, 0, 0]` across all **`4` mandatory clips (`Idle = 0`, `Sprint = 1`, `Fire = 2`, `KneelProne = 3`) × `4` keyframes (`0..3`) × `8` compass directions (`dir_8 ∈ 0..8` for `[0, +4500, +9000, +13500, +18000, -13500, -9000, -4500 cdeg]` camera-relative `hull_yaw_cdeg`) = `128` unclipped `24×24 px` frames** per infantry/hero archetype, packed in the **locked canonical LUT stride `frame_idx = base_frame_idx + (clip_idx as u16) * 32 + (dir_8 as u16) * 4 + (keyframe_idx as u16)`** (`keyframe_idx = anim_frame & 3`, identical across `M03b` `sim_bridge_gdext` and `M09a` `cargo xtask pixel-bake`; `6 × 128 = 768` frames/faction in `{faction}_units_atlas`, keeping total unit-atlas frames `~1,454–1,502 <= 2047` `FP16` `v_custom.r` & `2048×2` LUT cap and `< 1,860 <= 2,048 px` shelf height with `0` extra VRAM). For every frame, the raycaster computes relative pixel hit offsets `(du, dv_down)` from `[0, 0, 0]`, asserts raw hit span **`(max_du - min_du + 1) <= 20` and `(max_dv - min_dv + 1) <= 20`** (`0` raycast hits discarded, returning `Err(InfantryFrameBoundsOverflow)` on violation!), centers the hit box strictly inside `[2..=21] × [2..=21]` via **`origin_px = ((23 - min_du - max_du).div_euclid(2), (23 - min_dv - max_dv).div_euclid(2))`** so after the `1px` tactically tinted dark outer silhouette outline pass (`[1..=22] × [1..=22]`) every `24×24 px` frame preserves **`>= 1 px` transparent perimeter margin (`alpha == 0` on `x ∈ {0, 23}` and `y ∈ {0, 23}`)** across standing, elevated `MANPADS`, `Volkov`, and `KneelProne` poses (verified in `cargo test -p xtask --release` across all `18 × 128 = 2,304` frames + oversized-barrel negative falsification probe), and records exact ground-contact `[0, 0, 0]` foot **`pivot_offset_px = (origin_px.x - 12, origin_px.y - 12)`** in `row = 1` of the `2048×2 FORMAT_RGBA8 FrameRect LUT`.
     - **Deterministic Fixed-Point Orthographic Voxel Raycaster (`cargo xtask pixel-bake` & Miniaturized `M03b` `GreyboxPixelAtlasFactory`)**: Locked to **`30.00°` Pitch (`3000 cdeg`), `45.00°` Azimuth (`4500 cdeg`), sole `48×24 px` `2:1` tile diamond** (`0.1 m * S = 1.6 / √2 px` along view-right `X_view` × `cos(45°) = 1/√2` -> exact rational pixel projection **`u_px = 0.8 * (x_rot - y_rot)`** [`±0.8 px/voxel` = exact `48 px` `30`-voxel tile width, never `1.6/√2` per world axis!] and **`v_up_px = 0.8 * z_rot - 0.4 * (x_rot + y_rot)`** [`+0.8 px/voxel` vertical via `Y_g = (z_cm/100)*(√6/3)` = exact `24 px` tier step], orthographic ray `(-1, -1, -1)` in `(x_rot, y_rot, z_rot)` space with `z_view ∝ 3*(x_rot + y_rot) + 2*z_rot`, `Nearest-Neighbor`), applying **`-15.00°` (`-1500 cdeg`) `barrel_droop` pitch** in isotropic 3D voxel space around `turret` `pivot_vox` before projection, and automatically rendering `16`-dir `hull` (`16×3` Strike Jet bank states), `16/32`-dir `turret` + `-15° barrel_droop` frame, unclipped `24×24 px` `128`-frame articulated infantry/hero sheets (`>= 1px` transparent perimeter margin), and unclipped `1`-dir `64×64..208×192` structures (`>= 1px` transparent frame margin + `2 px` shelf padding) into all 4 outputs (`mipmaps/generate=false` on every texture):
       1. **`Diffuse`**: `.vox` `RGBA[color_index - 1]` albedo with integer-math semi-realistic lighting (upper-left warm sun key, cool sky fill, faint warm ground bounce, multi-radius AO + contact shadows, panel crevice darkening, and bevel specular catch; rendering reserved TeamColor palette indices `240..=247` as neutral shaded grayscale luminance so `ASTC 4×4`/`ETC2`/`S3TC` blocks NEVER bleed magenta into adjacent armor!) + post-pass **`1px` tactically tinted dark outer silhouette outline** (derived per-pixel from the adjacent solid pixel at ~25–31% luminance with slight cool bias, clamped dark) + binary alpha.
       2. **`View-Space Bevel Normal`**: **`3×3×3` local voxel neighborhood occupancy bevel smoothing blended with hit face normal (`normalize(n_face + k * grad_3x3x3)`)** — preventing `(0,0,0)` degenerate normals on `1`-voxel-thick wings/fins/barrels — transformed into camera View Space (`+X` right, `+Y` up, `+Z >= 0` clamped toward camera, with transparent background texels filled as neutral flat `(128, 128, 255, 255)` so **`BC5`/`EAC_RG`** `4×4` blocks never bleed edge normals into silhouettes) and reconstructed analytically in `pixel_sprite_25d_lit.gdshader`.
       3. **`Lossless RGBA8 Mask`**: `R = TeamColor` (from reserved `.vox` palette indices `240..=247`; `0` elsewhere), `G = Emissive` (from `MATL _emit` / faction emissive indices), `B = Metallic` (from `MATL _metal`), `A = 3D Voxel AO` (`255 = 1.0` unoccluded down to occluded radius-1/2 cavity + overhang/turret + `z_vox == 0` ground-contact shadow; `Mask = (0, 0, 0, 255)` on `1px` dark outline pixels so TeamColor never tints outlines).
       4. **`2048×2 FORMAT_RGBA8 FrameRect LUT`**: Lossless 2-texel shelf rect & exact projected center-relative `pivot_offset_px` (`[-128..+127]`) + deterministic `.png.import` sidecars. (`M03b`'s `GreyboxPixelAtlasFactory` runs the exact same miniaturized orthographic micro-voxel raycaster in `crates/sim_bridge_gdext` for 100% Day-1 shader/lighting parity!)
     - **Auxiliary `pixelforge-mcp` Path (`assets_raw/sprites/`)**: Retained strictly as a secondary pipeline for `2D` HUD/Codex icons (`forge_item_kit`), seamless `64×64` terrain tilesets (`forge_tileset`), and optional 2D sprite overrides (applying `size=0` resize, `chromakey` / `HFS` `background="white"` cleanup, `#12161E` `1px` outline, and `#FF00FF -> Mask.R` + neutral `Diffuse` conversion).
     - **Offline VFX Flipbook Source (`winkidney/pixelfx-godot` MIT -> `vfx_flipbook_atlas` in `cargo xtask pixel-bake`)**:
       - **Zero Runtime `Node2D` / `GDScript` VFX**: Embedding `addons/pixelfx` (`addons/pixelfx_particles`), `PixelFx2D` (`PixelFxAct2D`), or `PixelFxParticles2D` (`PixelFxParticlesAct2D`) inside `godot_client/` at runtime is **strictly forbidden** — preserving the `Node3D` `Hardware Z-Buffer` world (`Godot 4.4.1-stable`), `<= 140` Draw Calls cap, `0` scene nodes per effect, and `0` per-effect `GDScript` loops.
       - **Strict License & Military-SciFi Curated Allowlist (`https://github.com/winkidney/pixelfx-godot`, MIT)**: Strictly exclude **`gallery/fonts/PatchPixel-Regular.woff2`** (and `gallery/fonts/`, NOT covered by MIT per upstream `NOTICE.md`), exclude acted character/straw-target demos (`acts` / `moves/*`: `body.png`, `target.png`, `PixelFxAct2D`, and enforce `--no-actor` / `actor = false` `bare` buffers so upstream `Px.stockActor()` never renders into `meta.actor` effects!), and reject all non-military/fantasy categories (`arcane`, `holy`, `melee`, `moves`, `shadow`, `ice`, `nature`, `spawn`, `status`, `weather`, `ui`, `pickups`, `transitions`, `critters`). `cargo xtask pixel-bake` enforces a strict **`7`-category allowlist (`explosions`, `impacts`, `projectiles`, `lightning`, `scifi`, `fire`, `water`)** paired with curated military/physics/sci-fi effect IDs in `bake_manifest.json` (excluding comic/medieval entries such as `cartoon-pow`, `firework-*`, `arrow`, `magic-missile`, `parry`, `candle`/`torch`/`spirit-flame`) recolored deterministically via `ATC`/`VID`/`HFS` **`Oklab`** faction palettes (`tools/pixel_bake_pipeline/palettes_oklab.json`).
       - **Dual-Buffer (`color` + `light`) Offline Bake, `10–15 fps` Step-Decimation, Block-Safe Alpha & `<= 255 px` LUT Quantization (`M09a`/`M09b`)**: `cargo xtask pixel-bake` (`#![forbid(unsafe_code)]`) ingests deterministic seeded `pixelfx` sheets from `assets_raw/vfx_sheets/` (supporting both separated `<id>_color.png` + `<id>_light.png` + `.json` from `Baker.bake()` AND stock `./pfx sheets` `<id>.png` + Aseprite `.json` `meta.pixelfx` luminance/glow split, OR deterministically synthesizing seeded dual-buffer military/sci-fi flipbooks in pure safe Rust when raw sheets are absent), step-decimates `30–60 fps` clips to pixel-crisp **`10–15 fps`** flipbooks (`6–8` frames per `192×192` Superweapon climax layer [`<= 30` `192×192` frames total], `8–12` frames per `64×64..128×128` clip, `6–8` frames per `32×32` clip, skipping empty `all-zero` `color`/`light` layers so total frames stay `~400–550 <= 2048` [`frame_idx <= 2047` `FP16` limit] and `<= 2048×2048` Shelf-Pack height), quantizes/crops every VFX frame strictly to `48×24 px`-compatible canonical square tiers (**`32×32`, `64×64`, `96×96`, `128×128`, and up to `192×192 px` max for the `3` Superweapons — never exceeding the `u8` `<= 255 px` ceiling of `FORMAT_RGBA8 FrameRect LUT`**), applies `8 px` border `edge_fade` on `light` glow plus **`>= 4 px` nearest-opaque RGB edge dilation into `a == 0` pixels** while keeping smooth un-dithered coverage in `.a` (preventing `ASTC 4×4`/`ETC2_RGBA8`/`S3TC` `4×4` block black-halo bleed and stipple blur!), and Shelf-Packs (`2 px` padding) **`vfx_flipbook_atlas`** (`<= 2048×2048`, `mipmaps/generate=false`, Godot `res://` `ASTC 4×4 + ETC2` Mobile & `S3TC/BPTC` Desktop `1 B/px` = `<= 4.00 MiB` + lossless `2048×2 FORMAT_RGBA8 FrameRect LUT` = `16 KiB`, bundled inside `pixel_pack.pck <= 220 MB`, with pure-integer `_px`/`_ticks` clip metadata in `data/asset_manifest.json` — zero float `duration`/`fps`!).

2. **Mandatory Visual Systems (Zero Ambiguity)**:
   - **Double-Buffered `60 FPS` Dynamic-Sized Fog of War**: `sim_bridge_gdext` allocates `R8` textures (`fow_prev`, `fow_curr`) dynamically at match load to the exact map dimensions **`(fow_width, fow_height) = (map_w, map_h)`** (e.g., `128×128`, `192×192`, `256×256`, or custom editor dimensions — never hardcoded `256×256`!), packs local `SensorGrid4Hz` (`0=Shroud, 128=Explored, 255=Visual`) at `4–5 Hz`, and temporally interpolates (`mix(prev, curr, fow_lerp)`) using `uniform vec2 map_world_size_m` across terrain, water, buildings, units, and decals.
   - **3D Pixel-Textured Heightfield Terrain, Cliffs, Bridges & Dynamic Flood Water**: Each `16×16` chunk builds deterministic low-poly 3D geometry directly from `TilePacked4B` + `TerrainGrid` bridge/flood metadata (`Elevation Tiers 0..3` at `24 px` exact integer visual height = `√6 m` / tier, crisp stepped cliff faces, oriented ramps/bridges from `biome_slope`, `4`-biome nearest-neighbor pixel splatmaps, intact/destroyed dual-layer bridge meshes, and animated rising Flood Basin plane driven by `flood_wave_step`). Hardware `Z-Buffer` handles all occlusion between elevations, bridges, under-bridge ships, and air layers automatically.
   - **Tactical Overlays, Orthographic Picking Priority & Sensor-Rate Minimap (No `ImmediateMesh`)**: Instanced `MultiMesh` ground quads for Selection Rings + Health/Veterancy Bars (`Damaged & Selected`), shader-projected ground grids for Build Footprints (`green/red` over elevation) + Build Radius (`12t`/`5t`) + Weapon Range rings, and pooled ribbon `MultiMesh`es driven directly by `RenderFrameBuffer::waypoint_segments[256]`, `rally_points[32]`, `DrawFormation` slot previews, and **`1.0s` fading command confirmation lines** (`Move`/`Attack`/`Interact` feedback lines fading smoothly over `1.0s` via `COLOR.a` / `11`-bit `FP16`-safe `v_custom` without `ImmediateMesh` or mid-match reallocations). Orthographic picking in `IronHorizonSimBridge` (operating strictly over viewer-filtered `curr_frame.entities[0..visible_entity_count]`) enforces **`1. Direct Unit / Elevated Airframe Hit-Box > 2. Aircraft Ground-Projected Disc > 3. Structure Footprint / Apron`** (**strict `Unit > Structure` picking priority** over overlapping building footprints/aprons AND **dual aircraft picking** via either the elevated `Low-Alt`/`High-Alt` airframe hit-box OR its ground-projected reticle/shadow disc without shadow discs stealing clicks from ground units directly underneath), while Minimap texture & radar-blip layer uploads throttle to sensor cadence (**`4–10 Hz`** synced with `SensorGrid4Hz`; camera frustum rect still tracks smoothly at `60 FPS` with zero per-frame texture re-uploads).

3. **3-Bucket Pixel VFX (`vfx_flipbook_atlas`) & `Protected <=24ch` Spatial Audio**:
   - **3-Bucket `MultiMeshInstance3D` Routing over `vfx_flipbook_atlas` (`<= 2048×2048` + `2048×2 FORMAT_RGBA8 FrameRect LUT`, Pre-Allocated `512`/`512`/`128`, `0` Runtime `Node2D`/`GDScript` VFX)**: Uses `vfx_flipbook_25d.gdshader` (`filter_nearest`, `skip_vertex_transform`, piecewise `Δz_view`, dynamic `(map_w, map_h)` `FoW`, **`varying flat highp vec4 v_custom;`** with **`11`-bit `[0..2047]`** `FP16`-safe channels [`R = frame_idx 0..2047`, `G = alpha_or_intensity_u10 | (flip_x << 10)`, `B = scale_u10`, `A = flags_u11`] + built-in `COLOR` Oklab/fade tint, zero mid-match `multimesh_allocate_data`): routes `pixelfx` additive **`light` buffer** frames to **`Additive Pixel VFX`** `MultiMeshInstance3D` (`512` cap: muzzle flashes, plasma/Helion bursts, `Arc-Rail`/`EMP` lightning arcs — thermal-governed, `blend_add, depth_draw_never` depth-tested against `Hardware Z-Buffer` without writing opaque Z boxes), and routes **`color` buffer** frames to **`Alpha Cosmetic`** `MultiMeshInstance3D` (`512` cap: smoke, shrapnel, dirt, water spray — thermal-governed & hidden in `Strategic Zoom`) and **`Persistent Tactical Zones`** `MultiMeshInstance3D` (`128` cap: tactical smoke, radiation, `HazmatZone` fields — **strictly immune to thermal culling**) evaluating ordered **`4×4` Bayer dither procedurally in integer atlas-texel space** (`ivec2(atlas_px) & 3`) against `ALPHA_SCISSOR` (`depth_draw_opaque`) so `4×4` block compression never blurs `1 px` stipple while preserving `Hardware Z-Buffer` in `Node3D`. Paired with `1–2` DC pixel beam/tracer ribbons, `128/256` scorch/tread decals, water wakes, destruction sink + rubble sprite swap, `64–128` turret pop-off parabolic sprites, `Competitive Clarity Mode`, and FoW-gated Night Headlights.
   - Audio mixer: `4ch` `TAC-COM` Announcer/Alerts, `2ch` Unit Barks (`3.5s` CD), `18ch` Combat SFX (`±5%` pitch, routing `{Combat_Near [dry], Combat_Far [2.2 kHz LPF]} -> Combat SFX` parent sub-bus equipped with a **fast-attack `AudioEffectCompressor`** taming simultaneous multi-explosion transient peaks *before* `TAC-COM`/`Vacuum Duck` gain reduction and *before* summing into `Master` [`80 Hz` HPF & Limiter] alongside `3` adaptive faction music suites). `Opus 48 kHz 64–96 kbps` `AR+EN` voice + real-time DSP `Radio Squelch Bus`, `Acoustic Cluster Aggregation` (`16×16` chunk/`60ms`), `Command Room Mix` in Strategic Zoom, strict **`FoW Audio Gate`**, `9` Sub-Commander taunt banks (`6` offline triggers `>=25s` CD; Online PvP rationed to `Intro + Superweapon`; muted in `Competitive Clarity`), `100ms Lease` `CIWS` loops (`max 2` -> `Spin-Down Tail`), `Ricochet Ping` (`<=5000 bps`, `1.5s` CD), `0.4s` artillery whistle (`1`/chunk in Visual), and `0.15s` pre-blast `Vacuum Duck` (`-10 dB` on Combat/Music, `10s` CD; with lightweight `< 1 MB` procedural combat `PCM` stand-in synthesis in `M09b` informed by `winkidney/pixelfx-godot`'s `MIT` procedural SFX formulas when studio `audio_pack.pck` recordings are absent).

---

## 4. COMPLETE RTS GAMEPLAY RULES & EDGE CASES (ZERO AMBIGUITY)

1. **2-Tier Power System (Synchronized with `-15° Barrel Droop`)**:
   - **`Low Power` (`0 < power_produced < power_consumed`)**: Minimap stays interactive showing live **`Visual` sight only** while **Radar shuts off** (no Radar blips, no forward TBM drill radar warnings, no SW tracking; amber/red static border). Energy defenses (`Helion`, `Laser CIWS`, `SAM` radar) operate at **`50%` RoF & dimmed `50%`** (no barrel droop); `Tactical Domes` shut off; `Superweapon` countdown pauses; Building/Unit production slows **`-40%`**; `Late-Econ` slows **`-50%`**.
   - **`Total Blackout` (`power_produced == 0` OR `350t` Infiltrator power blackout)**: All electric/energy defenses shut down **`100%`** with **`-15° Barrel Droop`**, Radar off, `Tactical Domes` off, `Superweapon` paused, Building/Unit production slows **`-60%`**, `Late-Econ` slows **`-60%`**.
   - **`Overcharge`**: Power Plant toggle granting `+35%` power output at continuous self-wear down to `50%` HP.
2. **Precision Stealth (`optical_stealth`, `radar_stealth`, `Chameleon`)**:
   - **Movement Rule**: `Infiltrator` infantry remain cloaked while moving; heavy armored rigs with `Chameleon Plating` cloak **only while stationary or moving at `<=50%` max speed**.
   - **Firing Reveal**: Attacking breaks cloak for **`60t` (`3.0s`)** — reduced to **`40t` (`2.0s`)** with `HFS` Doctrine `Ghost_Frequency`.
   - **Proximity & Detection**: Any enemy unit within **`<=2.5` tiles (`7.5m`)** auto-reveals cloaked units (preventing invisible body-blocking). Dedicated detectors (`Recon/EW`, `UAV`, `Infiltrator`, `Point-Defense` turret) detect stealth at **`8–10` tiles**.
   - **Blind Splash**: `AttackGround` artillery/thermobaric splash deals **100% normal damage** to stealthed units inside its blast radius.
3. **Airspace, `OrphanLoiter`, `Low-Alt` Pad Independence & Altitude AA Matrix**:
   - **`Low-Alt` (`Gunships`, `UAVs`, `FPV Swarms`, `Korsar`, `Pegasus`, `Vortex`)** vs **`High-Alt` (`Strike Jets`, `Airborne Dropships`)**.
   - **`Low-Alt` Hover/VTOL Independence from Airfield Pads**: `Low-Alt` combat aircraft produced by the `Tactical Airfield` (`Attack Gunships`, `atc_pegasus_drone_carrier`, `atc_vortex_stealth_gunship`, `vid_korsar_air_cruiser`) launch directly to hover at `low_alt_cruise_z_cm = 450` over the Airfield rally point and **do NOT occupy or reserve any of the `4` fixed `Strike Jet` runway pads**! They carry sustained weapons (no `Auto-RTB` ammo cycle) and passively repair within any friendly Airfield's `air_repair_aura_radius_cm = 900` (`3` tiles). Only `High-Alt` `Strike Jets` (`Ammo = 2`) bind to the `4` Airfield runway pads (`max 4` Strike Jets per Airfield).
   - **Altitude Targeting**: `AutoCannon_CIWS` / `Point-Defense` engages **`Low-Alt` airframes** AND **intercepts `High-Alt` ordnance/missiles (`intercept_hp`)**, but **cannot directly target `High-Alt` jet airframes**. `Flak_SAM_AA` (`SAM`, `MANPADS`, `Mobile AA`) engages **both `Low-Alt` and `High-Alt` airframes**.
   - **Airfield Loss (`OrphanLoiter`)**: If an airborne `Strike Jet`'s home `Tactical Airfield` is destroyed, it auto-rebinds to any owned Airfield with a free pad. If none exists, it enters **`OrphanLoiter`** orbiting safely over the **nearest owned friendly structure** (zero fatal fuel crash; unable to reload ammo or repair until a pad becomes available).
4. **Economy, Hybrid `SetRallyPoint`, Anti-Exploit Build, Harvester Docking & Tunnels**:
   - **Build Radius**: `HQ/MCR = 12` tiles; **100% completed** `Production/Refinery = 5` tiles; `Power/Tech/Defenses = 0`.
   - **`Place-First Auto-Scaffold` + `Pay-As-You-Build`**: Immediate **`15%` non-refundable down-payment** (eliminates `$0` scaffold blocking), starts at `15% max_hp`, drains remaining `85%` linearly (`1` `Base & Tech` + `1` `Defenses & Strategic` parallel line; SW reveals immediately on Radar). On `$0` cash starvation, income distributes proportionally across unpaused queues. Cancel refunds `80% * paid_so_far * (hp / current_max_hp)`.
   - **Harvester Docking**: Each `Refinery` has **`2` deterministic docking bays** + FIFO approach queue; each Supply Node has **`3` concurrent gather slots**; Harvesters assert `rvo_mass = 6` inside Refinery aprons and auto-seek nearest safe node on depletion.
   - **Hybrid `SetRallyPoint` + `Auto Round-Robin`**: Issuing `SetRallyPoint` updates the **unified category rally point** (`Infantry` / `Vehicles` / `Air` / `Naval`) by default; selecting a single individual production structure directly overrides only that building's rally point. Production queues auto-balance via `min remaining_ticks, EntityId ASC`.
   - **`HFS` Forward TBM Tunnel Network (Landmass-Connected, Zero Deep-Water Crossing)**: `hfs_tbm_tunnel_hub` may be placed in explored passable ground within live `Visual` sight of any `HFS` unit (`>=10` tiles from enemy HQ) **provided the target tile shares a connected non-`Deep_Naval` landmass component with an existing friendly `hfs_command_hq` or completed `hfs_tbm_tunnel_hub` (zero `Deep_Naval` ocean-strait boring!) and lies within `max_bore_dist_cm = 14400` (`48` tiles) of the nearest friendly tunnel/HQ**. Starts a **`14s` (`280t`) seismic drill scaffold** at `15%` HP emitting an enemy Radar/Audio warning. Shared tunnel pocket holds **max `12` weight-slots** (`16` with `Subterranean_Logistics`; `Infantry = 1`, `Light = 1`, `MBT = 2`, `Colossus = 4`; `MCR`/`Air`/`Naval` disallowed); exits rate-limited to `1` entity per `12t` (`0.6s`; `8t` with Doctrine) per tunnel mouth.
5. **Squads, 2-Stage Kinematics, Multi-Weapon Entities, Overkill Avoidance, Veterancy, Bridges, Dams & Victory**:
   - **Entity Weapon Layout & In-Flight Projected Damage (`Overkill Avoidance`)**: **`<=2` native weapon slots** (`Primary` + optional `Secondary/AA`) + **`Fireport Proxy`** (delegating embarked infantry weapons from transport fireport sockets). Deterministic combat targeting (`M02b` & `M06`) tracks **`in_flight_projected_damage: i32`** per target entity (`Lz4Snapshot`-serialized): each launched entity-locked projectile (homing missiles, direct `AT_Kinetic_AP`/`AutoCannon` rounds, `Delayed-Tick Hitscan` overflow entries, and `BallisticArc` shells fired at stationary structures — omitting unguided `AttackGround` or slow unguided artillery against moving units so dodging units are never skipped) stores its exact launch-time **`(reserved_target_id: u32, reserved_damage: i32)`** (`BalanceMatrix`-modified expected damage, `Lz4Snapshot`-serialized) and subtracts that **exact stored `reserved_damage`** (clamped `>= 0`, guaranteeing zero cumulative drift even if mid-flight veterancy, cover, or armor facing changes) whenever the projectile terminates for ANY reason (impact, miss, `APS`/`CIWS` interception, `EMCON` deflection, or TTL expiry). Autonomous targeting (`Auto-Acquire`, `AttackMove`, `Guard`, and `AiCommander4Layer` micro) automatically deprioritizes doomed targets (`hp_current <= in_flight_projected_damage`) whenever adjacent live non-doomed enemies exist in range, while explicit human `CommandOpcode::AttackEntity` focus-fire orders continue firing until target death.
   - **2-Stage Locomotion (`O(1)` Island Pre-Check, `r <= 8` Radial Fallback & Anti-Stair-Step Tie-Break)**: Before invoking `ChunkedHpaStar` or `LazyFlowField`, navigation queries `TerrainGrid`'s per-domain **`domain_island_id`** (`Ground`, `Naval`, `Amphibious` `u16` connected components sharing non-corner-cutting step adjacency, coalesced via `dirty_domain_mask` + `O(perimeter)` local-ring fast path with `0` heap allocs; `Air` units bypass island checks): when a destination tile is impassable (cliff/water/building) or on a different `domain_island_id`, a **bounded radial ring search (`1 <= r <= 8` tiles, tie-broken by `(dist_sq_cm ASC, tile_y ASC, tile_x ASC)`)** snaps to the nearest valid tile sharing the unit's `(domain_island_id, clearance_tier)` or rejects isolated islands in **`O(1)`**. Stage 1 (`ChunkedHpaStar` + `LazyFlowField(Dest, Passability, Clearance, Version)` using octile integer step costs `1000` cardinal / `1414` diagonal + a **`1`-unit deterministic parent-step heading-change tie-break epsilon** and `cost[neighbor] + step_cost` vector lookup eliminating open-ground zig-zag stair-stepping + static-obstacle projection + mass-weighted `RVO 1/2/4/8`) -> Stage 2 non-holonomic controller (`Tracked` pivot + `55%` reverse; `Soft-Ackermann`; `Soft-Hydrodynamic` ship bow-thruster; `Hovercraft` drift; `Air` bank/pitch) with `20t` stuck-nudge recovery.
   - **Veterancy (`4` Ranks)**: `Rookie (0)` -> `Veteran (1)` (`1.0x` cost killed: `+10% DPS/+10% HP`) -> `Elite (2)` (`2.5x`: `+20% DPS/+15% HP/+4% Speed`) -> `Heroic (3)` (`5.0x`: `+30% DPS/+25% HP/+8% Speed/+2%/s` OOC repair; `+45%` shared cap). Squads keep veterancy while `>=1` member lives.
   - **Bridges & Dams**: Destroyed bridge kills non-amphibious deck units (amphibious/hover drop into water); **Engineers repair destroyed bridge abutments (`12s` channel, `$500`)**. Breached Dam triggers deterministic `BFS` flood wave (`1` chunk / `15t` over `240t`, `900` `Artillery_HE_Siege` wave damage + sweeping light units), permanently converting basin tiles to `Shallow_Amphibious` water.
   - **Victory / Defeat (`MCR` Recovery Preserved) & Deterministic Stalemate Detector**: A player is eliminated upon **`Surrender`**, OR when **`vital_entity_count == 0` (`0` Command HQs and `0` MCRs) AND NOT (`has_completed_war_factory && (cash >= 2500 || mcr_in_wf_queue)`)**. Losing a Command HQ while holding a completed `War Factory` and `>= $2,500` (or an `MCR` already building) keeps the player alive to rebuild their `MCR`. Anti-hide: `0` completed structures for `90s` (`1,800t`) reveals all remaining entities globally. **Deterministic Stalemate Detector (`Skirmish / Ranked / Custom PvP` only; disabled by default in `ScenarioRunner` missions)**: If **`0` completed structure/unit/upgrade/doctrine constructions** (immune to 1-tick scaffold/queue start-and-cancel grief loops!), **`0` `> 0`-credit Harvester ore gathering/deposits** (passive trickle alone does not reset), and **`0` `> 0` HP/shield combat damage dealt to an active opposing-team player's entity** (strictly excluding `Overcharge` self-wear, self/allied splash, and neutral props/bridges/garrisons) occur across a continuous **`6,000`-tick (`5` min)** window, a visible **`2,400`-tick (`2` min)** warning countdown activates in `PlayerHudTelemetry::stalemate_warning_ticks` (`2400 -> 0`); any qualifying completion, Harvester ore deposit, or opposing-team combat damage immediately cancels the warning and resets the counter to `0`, otherwise reaching `0` ends the match deterministically as a Draw (`match_outcome = 3 [DrawNoContest]`, `match_end_reason = 5 [StalemateDraw]`, serialized in `Lz4Snapshot` and settled cleanly without triggering a desync bug dump).
   - **Friendly Fire**: `0%` direct weapons; `25%` allied splash on `Artillery_HE_Siege` / `Thermobaric_Hazmat`; `50%` self-damage on Superweapons / `SelfDetonate` / `Overcharge`.

6. **Canonical Entity-Center `[0, 0, 0]` Socket Tables (`data/sockets_m02_tables.json` — Authored in `M02a`, Verified in `M09a`)**:
   - **Coordinate & Heading Law (Zero Corner-vs-Center Mixups!)**: Every socket offset (`_cm`, pure integers; **`1 Voxel = 10 cm` -> `offset_cm == offset_vox * 10`** across `.vox` `nTRN` nodes and `bake_manifest.json` in `M09a`) across ALL structures and vehicles is measured strictly relative to the **Entity Footprint Center `[0, 0, 0]`** with local forward **`+Y` (`local_forward_cdeg = 9000`, South Front Apron for unrotated structures; rotated into world space by `yaw_cdeg - 9000` for vehicles such as IFV/Hover fireports & rear disembark ramps)**, `+X` = local right/East (`0 cdeg`), `+Z` = Height Above Ground. `M02a` writes `data/sockets_m02_tables.json` from the tables below; `M09a`'s `.vox` rig & `tools/pixel_bake_pipeline/bake_manifest.json` read and verify `100%` parity against `M02a`.
   - **A. Supply Refinery (`3×3` = `900×900 cm`, bounds `[-450..+450]`) & `3`-Slot Supply Nodes (`1×1` = `300×300 cm`)**:
     - *Refinery (`{atc,vid,hfs}_supply_refinery`)*: `apron_rvo_zone_cm: min=[-450, 300, 0], max=[450, 800, 0], harvester_rvo_mass=6`, FIFO queue, `facing_cdeg=9000` (`+Y` South):
       - `bay_0` (West): `queue_staging=[-200, 670, 0]`, `approach=[-200, 490, 0]`, `dock_slot=[-200, 250, 20]`, `exit=[-310, 610, 0]`, `crane=[-200, 130, 340]`.
       - `bay_1` (East): `queue_staging=[200, 670, 0]`, `approach=[200, 490, 0]`, `dock_slot=[200, 250, 20]`, `exit=[310, 610, 0]`, `crane=[200, 130, 340]`.
     - *Supply Nodes (`neutral_ore_standard`, `neutral_ore_rich`, `80t` gather / `$600`)*: `slot_0: pos=[0, 210, 0], approach=[0, 350, 0]`; `slot_1: pos=[210, 0, 0], approach=[350, 0, 0]`; `slot_2: pos=[-210, 0, 0], approach=[-350, 0, 0]`.
   - **B. TBM Tunnel, Garrison, Transports & Factory/Barracks/Shipyard Rollouts (Center-Origin `_cm`)**:
     - `tunnel_network_node` (**`hfs_tbm_tunnel_hub` ONLY** — `2×2`, bounds `[-300..+300]`; `hfs_strategy_center` is NOT a tunnel mouth): `portal_center=[0, 0, 40]`, `emerge_clip_z=40`, `exit_primary=[0, 380, 0]`, `exit_fallback_arc=[[-180,360,0], [180,360,0], [-380,140,0], [380,140,0], [0,-380,0]]`, `fireports=[[0,240,140], [240,0,140], [0,-240,140], [-240,0,140]]`, `pocket_cap=12`, `exit_throttle_ticks=12`, `forward_drill_ticks=280`, `min_enemy_hq_dist_cm=3000`, `max_bore_dist_cm=14400`, `forbid_deep_naval_crossing=true`.
     - `garrison_fireports` (`{atc,vid}_garrison_bunker`, `civ_garrison_2x2` `[-300..+300]`; `1.5x` scaled on `civ_garrison_3x3`): `exit_primary=[0, 380, 0]`, `exit_fallback_arc=[[-160,380,0], [160,380,0], [380,0,0], [-380,0,0]]`, `fireports=[[0,260,180], [260,0,180], [0,-260,180], [-260,0,180], [180,180,180], [-180,180,180]]`, `flag_socket=[0, 0, 360]`.
     - `transport_fireport_2` (`IFVs`): `exit_primary=[0, -260, 0]`, `exit_fallback_arc=[[-180,-220,0], [180,-220,0]]`, `fireports=[[-100,80,140], [100,80,140]]`. `transport_fireport_1` (`Amphib Hover`): `fireports=[[0,80,140]]`.
     - `war_factory_rollout` (`3×3`, `[-450..+450]`): `rollout_origin=[0, 0, 20]`, `exit_primary=[0, 530, 0]`, `exit_fallback_arc=[[-210,530,0], [210,530,0], [0,690,0]]`, `repair_aura_radius_cm=900`.
     - `barracks_spawn` (`2×2`, `[-300..+300]`): `exit_primary=[0, 380, 0]`, `exit_fallback_arc=[[-160,380,0], [160,380,0], [0,520,0]]`.
     - `shipyard_slipway` (`4×4`, `[-600..+600]`): `slipway_origin=[0, -40, 0]`, `exit_primary=[0, 680, 0]`, `exit_fallback_arc=[[-240,680,0], [240,680,0]]`, `repair_aura_radius_cm=900`.
   - **C. `4`-Pad Tactical Airfield FSM (`4×4` = `1200×1200 cm`, bounds `[-600..+600]`, Forward-Only Longitudinal Runways)**:
     - Twin longitudinal runways at `x = -260` (West) and `x = +260` (East) terminating at `y = +540, z = 220`, **`heading_cdeg = 9000`** (`+Y` South, matching Refinery `facing_cdeg = 9000`!). Every pad taxis strictly **forward (`Δy = +100 cm`)** onto its runway with `600–880 cm` forward takeoff roll and **zero backward reversal**:
       - `pad_0` (Rear-West): `park=[-440, -440, 40]`, `rearm=[-540, -440, 100]`, `taxi_entry=[-260, -340, 40]`, `runway_start=[-260, -340, 40]`, `runway_end=[-260, 540, 220]`.
       - `pad_1` (Rear-East): `park=[440, -440, 40]`, `rearm=[540, -440, 100]`, `taxi_entry=[260, -340, 40]`, `runway_start=[260, -340, 40]`, `runway_end=[260, 540, 220]`.
       - `pad_2` (Mid-West): `park=[-440, -160, 40]`, `rearm=[-540, -160, 100]`, `taxi_entry=[-260, -60, 40]`, `runway_start=[-260, -60, 40]`, `runway_end=[-260, 540, 220]`.
       - `pad_3` (Mid-East): `park=[440, -160, 40]`, `rearm=[540, -160, 100]`, `taxi_entry=[260, -60, 40]`, `runway_start=[260, -60, 40]`, `runway_end=[260, 540, 220]`.
     - Constants: `sequential_takeoff_stagger_ticks=12`, `orphan_loiter_radius_cm=1350`, `air_repair_aura_radius_cm=900`, `radar_tower_cm=[0, -480, 460]`, `low_alt_cruise_z_cm=450`, `high_alt_cruise_z_cm=900`. (`Low-Alt` VTOL/Gunships do NOT reserve `pad_0..pad_3`.)

---

## 5. COMPLETE `7x8` MATRIX, TECH TREE & CLOSED `149/149` ENTITY BLUEPRINT (`87` UNITS + `48` STRUCTURES + `14` NEUTRAL/SUB)

### Verified Pure-Integer `data/balance_matrix.json`
```json
{
  "schema_version": 4,
  "tile_size_cm": 300,
  "elevation_step_cm": 300,
  "global_multiplier_clamp_bps": [2500, 22500],
  "directional_armor_bps": { "front": 10000, "side": 12500, "rear": 15000, "top_attack": 12500 },
  "cover_state_bps": { "rubble_dr": 3500, "garrison_dr": 5000, "clears_cover_active_only_bonus": 15000 },
  "emp_rules_ticks": { "disable_min_ticks": 50, "disable_max_ticks": 80, "grace_period_ticks": 180 },
  "armor_classes": [
    "Infantry_Unarmored", "Light_Vehicle_Drone", "Heavy_Armor",
    "Aircraft_Light_Air", "Naval_Hull", "Structure_Light", "Structure_Reinforced"
  ],
  "damage_matrix_bps": {
    "SmallArms_MG":       [15000,  8000,  3000,  6500,  3000,  6000,  3000],
    "AutoCannon_CIWS":    [10500, 14500,  5000, 11500,  6000,  8000,  4000],
    "AT_Kinetic_AP":      [ 5500, 13000, 15500,  3500, 12500, 11500,  9500],
    "ATGM_TopAttack":     [ 4000, 12000, 12500,  5000, 12500, 10500,  9500],
    "Flak_SAM_AA":        [ 4500, 10500,  3500, 16500,  4500,  5000,  3500],
    "Artillery_HE_Siege": [14500, 10500,  9500,  3000, 11000, 16000, 16500],
    "Thermobaric_Hazmat": [16500, 11000,  7000,  3000,  8000, 15000, 13000],
    "Helion_Arc_Energy":  [11000,  7500, 14500,  6000, 12500, 13000, 12000]
  }
}
```

### Complete `3`-Tier Tech Tree (`prerequisites[]`) & Schema Rules
- **JSON Schema Rules**:
  - `produced_by` MUST be a JSON array (`string[]`, e.g., `["atc_war_factory", "atc_naval_shipyard"]` for `#18` Amphibious Assault units, `["atc_war_factory"]` for standard vehicles).
  - **Atlas Assignment Rule**: All `#18` Amphibious Assault units live in **`{faction}_units_atlas`** (NEVER `{faction}_naval_atlas`) so they remain renderable when built from `War Factory` on dry maps where `*_naval_atlas` is unloaded! Only strictly `Naval`-domain ships (`#19`, `#20`) and `Naval Shipyard` (`#10`) live in `{faction}_naval_atlas`.
  - Every `EmpPulse` full-disable duration MUST lie inside `[emp_rules_ticks.disable_min_ticks=50, disable_max_ticks=80]` (`EmpSlow` is a separate speed-reduction debuff, not an EMP disable).
- **Tier 1 (`Command HQ`)**: `Power Plant`, `Refinery`, `Barracks` (`Line Infantry, ATGM/MANPADS, Engineer`), `Bunker / TBM Tunnel`, `Point-Defense Turret`.
- **Tier 1.5 (`Refinery`)**: `War Factory` (`Harvester, Recon/EW, IFV, MBT, Mobile AA, MCR, Amphibious`), `Anti-Armor Turret`, `Naval Shipyard` (`Amphibious, Naval Escort` on water maps).
- **Tier 2 (`Drone/EW Hub` — requires `War Factory`)**: `Infiltrator`, `Recon UAV`, `FPV Swarm`, `Siege/Spec Unit`, `Tactical Airfield` (`Gunship, Strike Jet`), `SAM EMCON Site`.
- **Tier 3 (`Strategy Center` — requires `Drone/EW Hub`)**: `Commando Hero (Limit 1)`, `Tier-3 Colossus`, `Capital Ship`, `Sub-Commander Exclusive Prototype`, `Late-Econ (Max 3)`, `Tactical Dome`, `Doctrines (Pick 1)`, `Superweapon (Limit 1)`.

### `5` Mandatory Baseline Counter Floor Pillars (Verified by `cargo xtask validate-ruleset` & `M07a`)
Every base faction AND every one of the `9` Sub-Commanders MUST retain full roster coverage across ALL `5` pillars (no Sub-Commander variant swap may delete a pillar!):
1. **Anti-Armor (`AT`) Pillar**: `>= 1` Tier-1/1.5 unit with `ATGM_TopAttack` or `AT_Kinetic_AP` (`>= 12500 bps` vs `Heavy_Armor`).
2. **Dual-Altitude Anti-Air (`AA`) Pillar**: `>= 1` Tier-1/1.5 mobile `Flak_SAM_AA` unit engaging BOTH `Low-Alt` and `High-Alt` airframes (`MANPADS` + `Mobile SAM`).
3. **Stealth Detection (`Detect`) Pillar**: `>= 1` Tier-1.5/T2 mobile detector (`Detect >= 8t`) AND `>= 1` static detection turret (`Point-Defense`).
4. **Anti-Garrison / Cover-Clearing (`ClearsCover`) Pillar**: `>= 1` Tier-2 unit carrying `ClearsCover` (`Artillery_HE_Siege` or `Thermobaric_Hazmat`) to flush bunkers/garrisons/rubble.
5. **Anti-Swarm / Anti-Infantry (`AI/CIWS`) Pillar**: `>= 1` Tier-1/1.5 `SmallArms_MG` or `AutoCannon_CIWS` unit countering infantry squads and `FPV` drone swarms.

### Part A — `60` Canonical Base Units (`20 × 3` Factions)
| # | Tier | `produced_by[]` | Role (`Squad/Domain`) | `ATC` | `VID` | `HFS` | Core Traits / Notes |
| :-: | :-: | :--- | :--- | :--- | :--- | :--- | :--- |
| 01 | T1 | `[Barracks]` | Line Infantry `[5]` | `atc_sentinel_squad` | `vid_shock_guards` | `hfs_raider_cell` | `SmallArms_MG`, Garrisonable |
| 02 | T1 | `[Barracks]` | ATGM/MANPADS `[4]` | `atc_lancer_missile_squad` | `vid_anvil_heavy_at` | `hfs_viper_ambush_team` | `ATGM_TopAttack` + `Flak_SAM_AA` (`Low+High`) |
| 03 | T1 | `[Barracks]` | Combat Engineer `[1]` | `atc_field_sapper` | `vid_iron_pioneer` | `hfs_salvage_rigger` | Capture, Repair, Bridge Repair (`$500/12s`) |
| 04 | T2 | `[Barracks]` | Stealth Infiltrator `[1]` | `atc_specter_agent` | `vid_cipher_saboteur` | `hfs_chameleon_operative` | `CloakRule(mobile)`, `InfiltrateTag`, `Detect(8t)` |
| 05 | T3 | `[Barracks]` | Commando Hero `[1, L1]` | `atc_cmdr_solis` | `vid_marshal_volkov` | `hfs_zero_trace` | Crush-immune, `2` weapons + active ability (see below) |
| 06 | T1.5 | `[WarFactory]` | Recon / EW Rover | `atc_hound_ew_rover` | `vid_wolfhound_recon` | `hfs_jackal_buggy` | `AutoCannon_CIWS`, `Detect(10t)`, `EW_Jam` |
| 07 | T1.5 | `[WarFactory]` | Troop / Fireport IFV | `atc_striker_ifv` | `vid_bulwark_apc` | `hfs_nomad_gun_rig` | `Transport(2)`, `Fireport(2)`, `AutoCannon_CIWS` |
| 08 | T1.5 | `[WarFactory]` | Main Battle Tank | `atc_vanguard_mbt` | `vid_ursus_mbt` | `hfs_hyena_salvage_tank` | `AT_Kinetic_AP`, `Crush(1)`; `ATC`:`APS`; `HFS`:`Salvage` |
| 09 | T1.5 | `[WarFactory]` | Mobile AA / `EMCON` | `atc_phalanx_aa_carrier` | `vid_hailstorm_flak_sam` | `hfs_mantis_aa_truck` | `Flak_SAM_AA` (`Low+High`), `EMCON` |
| 10 | T2 | `[WarFactory]` | Siege / Faction Spec | `atc_helion_beam_tank` | `vid_inferno_thermo_mlrs` | `hfs_breacher_rover` | `ATC`:`BeamCascade`; `VID`:`HazmatZone`; `HFS`:`SelfDetonate` |
| 11 | T3 | `[WarFactory]` | Tier-3 Colossus | `atc_centurion_rail_tank` | `vid_goliath_colossus` | `hfs_basilisk_siege_crawler` | `Clearance(2)`, `Crush(2)`, `2` weapons |
| 12 | T1.5 | `[WarFactory]` | Supply Harvester | `atc_mule_harvester` | `vid_titan_ore_crawler` | `hfs_scavenger_hauler` | `Harvester($600/80t)`, `2`-bay docking |
| 13 | T1.5 | `[WarFactory]` | Mobile HQ (`MCR`) | `atc_command_mcr` | `vid_command_mcr` | `hfs_command_mcr` | `McrDeploy(HQ)`, `VitalEntity` |
| 14 | T2 | `[DroneHub]` | Recon UAV (`Low-Alt`) | `atc_owl_recon_uav` | `vid_watchman_uav` | `hfs_locust_micro_uav` | `Detect(10t)`, hub-bound loiter |
| 15 | T2 | `[DroneHub]` | Loitering `FPV` `[4]` | `atc_dart_fpv_swarm` | `vid_hammer_fpv_swarm` | `hfs_hornet_fpv_swarm` | `ATGM_TopAttack`, battery dive `SelfDetonate` |
| 16 | T2 | `[Airfield]` | Attack Gunship (`Low`) | `atc_falcon_gunship` | `vid_bison_heavy_gunship` | `hfs_vulture_twin_raider` | `Move-Fire`, `2` weapons (`MG/CIWS` + `ATGM`), pad-independent |
| 17 | T2 | `[Airfield]` | Strike Jet (`High-Alt`) | `atc_talon_strike_jet` | `vid_condor_tactical_jet` | `hfs_shrike_rocket_jet` | `Ammo(2)`, `Auto-RTB` (`4` pads), `OrphanLoiter` |
| 18 | T1.5 | `[WarFactory, Shipyard]` | Amphibious Assault | `atc_riptide_hover_ifv` | `vid_kraken_amphib_apc` | `hfs_barracuda_hover_skiff` | `Amphibious`, `Transport(1)`, `Fireport(1)`, **`*_units_atlas`** |
| 19 | T1.5 | `[Shipyard]` | Naval Escort *(`Water`)* | `atc_trident_laser_corvette` | `vid_storm_arc_frigate` | `hfs_corsair_rocket_boat` | `Naval`, `2` weapons (surface + `AA/CIWS`), `*_naval_atlas` |
| 20 | T3 | `[Shipyard]` | Capital Ship *(`Water`)* | `atc_poseidon_ucav_carrier` | `vid_typhoon_siege_cruiser` | `hfs_hydra_drone_barge` | `Naval`, `2` weapons (`Siege/Drones` + `SAM`), `*_naval_atlas` |

### Part B — `18` Sub-Commander Swapped Variants (JSON `"extends"` Inheritance — `15` Vehicle/Air Reuse Parent Hull + Turret/Trim Swap; `3` Infantry Inherit Base Paper-Doll Slots + Bake Distinct `128`-Frame Sheets)
| Sub-Commander | Variant Unit ID | `"extends"` Parent | Concrete Delta (Weapons / Traits / Stat Modifiers) |
| :--- | :--- | :--- | :--- |
| `atc_vance_air_drone` | `atc_talon_sead_jet` | `atc_talon_strike_jet` | Swaps bombs for `ARM` homing (`EMCON` deflectable) + `60t` Radar `EMP` |
| `atc_vance_air_drone` | `atc_emp_fpv_swarm` | `atc_dart_fpv_swarm` | `-35%` hull dmg, adds `EmpPulse(55t)` on dive impact |
| `atc_sterling_helion_def` | `atc_vanguard_prism_mbt` | `atc_vanguard_mbt` | Swaps `120mm AP` -> `Helion_Arc_Energy` w/ `BeamCascade(1, 4500 bps)` |
| `atc_sterling_helion_def` | `atc_striker_ciws_ifv` | `atc_striker_ifv` | Swaps autocannon -> `Laser_CIWS` (`InterceptOrdnance`), `cargo_slots: 1` |
| `atc_kael_specops` | `atc_pathfinder_squad` | `atc_sentinel_squad` | `squad_size: 4`, adds `CloakRule(stationary)`, `+2t` sight, `Detect(8t)` |
| `atc_kael_specops` | `atc_falcon_recon_gunship` | `atc_falcon_gunship` | Adds `radar_stealth: true` + `TargetMark(+15% dmg, 80t)`, `-15%` HP |
| `vid_kozlov_heavy_air` | `vid_ursus_era_mbt` | `vid_ursus_mbt` | Adds `ReactivePlating` (`APS` `100t` CD), `+$150` cost, `-8%` speed |
| `vid_kozlov_heavy_air` | `vid_bison_armored_gunship` | `vid_bison_heavy_gunship` | `+20%` HP, dual `AutoCannon_CIWS` + `ATGM`, `-12%` speed |
| `vid_morozova_thermo_siege` | `vid_pyro_assault_guards` | `vid_shock_guards` | `squad_size: 4`, swaps to `Thermobaric_Hazmat` (`ClearsCover`, `5t` range) |
| `vid_morozova_thermo_siege` | `vid_bulwark_mortar_apc` | `vid_bulwark_apc` | Swaps turret -> `12t` incendiary mortar (`HazmatZone(120t)`, `ClearsCover`) |
| `vid_chen_arc_emp` | `vid_wolfhound_emp_rover` | `vid_wolfhound_recon` | Swaps gun -> `Arc-Rail` disruptor (`ChainJump(1)` + `EmpPulse(50t)`, `120t` CD) |
| `vid_chen_arc_emp` | `vid_hailstorm_arc_sam` | `vid_hailstorm_flak_sam` | `Flak_SAM_AA` adds `EmpSlow(30t, -35% speed)` vs Air/Drones (slow debuff, not full EMP) |
| `hfs_rook_tunnel_swarm` | `hfs_sapper_raider_cell` | `hfs_raider_cell` | `+25%` tunnel heal + `AntiStructure` satchel ability (`200t` CD) |
| `hfs_rook_tunnel_swarm` | `hfs_hornet_hive_swarm` | `hfs_hornet_fpv_swarm` | `squad_size: 5`, `+20%` battery duration, tighter dive weave |
| `hfs_nyx_ew_chameleon` | `hfs_hyena_ambush_tank` | `hfs_hyena_salvage_tank` | Adds `CloakRule(<=50% speed)` + `AmbushFirstStrike(+20% dmg)`, `-10%` HP |
| `hfs_nyx_ew_chameleon` | `hfs_jackal_spoofer_buggy` | `hfs_jackal_buggy` | Adds `RadarSpoof(3 blips, 10t)` + `EW_Jam(8t)` aura |
| `hfs_kestrel_breach_hazmat` | `hfs_hazmat_breacher_rover` | `hfs_breacher_rover` | `SelfDetonate` leaves `HazmatZone(180t)` (`Thermobaric_Hazmat`, `ClearsCover`) |
| `hfs_kestrel_breach_hazmat` | `hfs_nomad_rocket_rig` | `hfs_nomad_gun_rig` | Swaps autocannon -> `14t` `Artillery_HE_Siege` salvo rack (`ClearsCover`, keeps `Fireport`) |

### Part C — `9` Sub-Commander Exclusive Tier-3 Prototypes (`1` Unique Hull/Turret Pixel Atlas Each)
| Sub-Commander | Prototype ID | Producer | Cost / HP / Speed | Weapons (`<=2`) & Signature SAGE Traits |
| :--- | :--- | :--- | :--- | :--- |
| `atc_vance_air_drone` | `atc_pegasus_drone_carrier` | Airfield (`Low-Alt`, pad-free) | `$2,200` / `1,150` / `10.5 m/s` | W1: `DroneBaySpawner(2 micro-drones / 200t)`; W2: `Laser_CIWS` (`InterceptOrdnance`) |
| `atc_sterling_helion_def` | `atc_helios_citadel_tank` | WarFactory | `$2,600` / `2,100` / `5.1 m/s` | W1: Heavy `Helion_Arc_Energy` (`BeamCascade(2)`); Trait: `ShieldAura(-25% splash, 9m)` |
| `atc_kael_specops` | `atc_vortex_stealth_gunship` | Airfield (`Low-Alt`, pad-free) | `$2,100` / `640` / `15.5 m/s` | W1: Twin `ATGM_TopAttack`; W2: `SmallArms_MG`; `CloakRule(mobile)` + `radar_stealth` |
| `vid_kozlov_heavy_air` | `vid_korsar_air_cruiser` | Airfield (`Low-Alt`, pad-free) | `$2,800` / `2,200` / `7.5 m/s` | W1: `Artillery_HE_Siege` belly bombard (`ClearsCover`); W2: `Flak_SAM_AA` dorsal turret |
| `vid_morozova_thermo_siege` | `vid_volcano_siege_howitzer` | WarFactory | `$2,500` / `1,250` / `5.4 m/s` | W1: `24t` `Artillery_HE_Siege` (`HazmatZone(200t)`, `ClearsCover`); W2: `AutoCannon_CIWS` |
| `vid_chen_arc_emp` | `vid_magnetar_arc_colossus` | WarFactory | `$2,700` / `2,050` / `5.2 m/s` | W1: Twin `Helion_Arc_Energy` (`ChainJump(3, 7500 bps)`); Ability: `EmpShockwave(60t, 240t CD)` |
| `hfs_rook_tunnel_swarm` | `hfs_termite_assault_borer` | WarFactory | `$2,100` / `1,450` / `7.2 m/s` | W1: Twin `AutoCannon_CIWS`; `Transport(4)` + `SubterraneanBurrow(18t, 80t telegraph)` |
| `hfs_nyx_ew_chameleon` | `hfs_eclipse_holo_tank` | WarFactory | `$2,250` / `1,300` / `8.4 m/s` | W1: `AT_Kinetic_AP` rail cannon; W2: `AutoCannon_CIWS`; `CloakRule(<=50%)` + `HoloDecoy(2, 200t)` |
| `hfs_kestrel_breach_hazmat` | `hfs_scourge_rocket_crawler` | WarFactory | `$2,450` / `1,650` / `5.8 m/s` | W1: `21t` `6`-rocket `Thermobaric_Hazmat` (`HazmatZone(180t)`, `ClearsCover`); W2: `Flak_SAM_AA`; `Salvage` |

### Part D — `48` Canonical Faction Structures (`45` Buildable `15 × 3` + `3` Command HQs from `MCR` — All `48` Armor-Classified)
| # | Role (`UI Tab`) | Tiles | Frame (`px`) | Armor Class | `ATC` | `VID` | `HFS` | Key Notes / Sockets |
| :-: | :--- | :-: | :-: | :--- | :--- | :--- | :--- | :--- |
| 01 | Command HQ *(from MCR)* | `4×4` | `208×192` | `Structure_Reinforced` | `atc_command_hq` | `vid_command_hq` | `hfs_command_hq` | `build_radius = 12t`, `VitalEntity` |
| 02 | Power Plant (`Base`) | `2×2` | `112×112` | `Structure_Light` | `atc_fusion_plant` | `vid_reactor_core` | `hfs_modular_generator` | `+100` Power (`+135` `Overcharge`) |
| 03 | Supply Refinery (`Base`) | `3×3` | `160×144` | `Structure_Light` | `atc_supply_refinery` | `vid_supply_refinery` | `hfs_supply_refinery` | `2` Dock Bays (§4.6.A), `build_radius = 5t` |
| 04 | Infantry Barracks (`Base`) | `2×2` | `112×112` | `Structure_Light` | `atc_infantry_barracks` | `vid_infantry_barracks` | `hfs_infantry_barracks` | `barracks_spawn` (§4.6.B), `build_radius = 5t` |
| 05 | War Factory (`Base`) | `3×3` | `160×144` | `Structure_Reinforced` | `atc_war_factory` | `vid_war_factory` | `hfs_war_factory` | `war_factory_rollout`, Ground Repair `900cm` |
| 06 | Drone / EW Hub (`Base`) | `2×2` | `112×112` | `Structure_Light` | `atc_drone_ew_hub` | `vid_drone_ew_hub` | `hfs_drone_ew_hub` | Tier-2 unlock, spinning radar overlay |
| 07 | Tactical Airfield (`Base`) | `4×4` | `208×192` | `Structure_Light` | `atc_tactical_airfield` | `vid_tactical_airfield` | `hfs_tactical_airfield` | `4` Strike Jet Pads (§4.6.C), Air Repair `900cm` |
| 08 | Strategy Center (`Base`) | `3×3` | `160×144` | `Structure_Reinforced` | `atc_strategy_center` | `vid_strategy_center` | `hfs_strategy_center` | Tier-3 & Doctrines unlock |
| 09 | Late-Econ `[Max 3]` (`Base`) | `2×2` | `112×112` | `Structure_Light` | `atc_orbital_uplink` | `vid_industrial_foundry` | `hfs_smelting_exchange` | `$25/s` (`-50%` LowPower / `-60%` Blackout) |
| 10 | Naval Shipyard *(`Water`)* | `4×4` | `208×192` | `Structure_Reinforced` | `atc_naval_shipyard` | `vid_naval_shipyard` | `hfs_naval_shipyard` | `*_naval_atlas`, `shipyard_slipway` |
| 11 | Bunker / TBM Tunnel (`Def`) | `2×2` | `112×112` | `Structure_Reinforced` | `atc_garrison_bunker` | `vid_garrison_bunker` | `hfs_tbm_tunnel_hub` | `ATC/VID`: `2` squads; `HFS`: `12`-slot Tunnel |
| 12 | Anti-Armor Turret (`Def`) | `2×2` | `112×112` | `Structure_Reinforced` | `atc_rail_pillbox` | `vid_cannon_casemate` | `hfs_atgm_pillbox` | `16`-dir turret + `TotalBlackout` droop |
| 13 | Point-Defense CIWS (`Def`) | `1×1` | `64×64` | `Structure_Reinforced` | `atc_laser_ciws_turret` | `vid_autocannon_bunker` | `hfs_ciws_flak_turret` | `Low-Alt` hulls + `High-Alt` ordnance intercept |
| 14 | SAM EMCON Site (`Def`) | `2×2` | `112×112` | `Structure_Reinforced` | `atc_sam_emcon_site` | `vid_sam_emcon_site` | `hfs_sam_emcon_site` | `Low+High` airframes, `EMCON` toggle |
| 15 | Tactical Dome (`Def`) | `2×2` | `112×112` | `Structure_Light` | `atc_shroud_dome` | `vid_bastion_curtain_node` | `hfs_chameleon_spoof_dome` | Shuts off on `Low Power` & `Total Blackout` |
| 16 | Superweapon `[L1]` (`Def`) | `4×4` | `208×192` | `Structure_Reinforced` | `atc_solaris_orbital_lance` | `vid_tremor_siege_salvo` | `hfs_eclipse_tectonic_swarm` | `$4,500`, `240s`, `-150` Power, `<=45%` mitigation |

### Part E — `14` Canonical Neutral & Spawned Sub-Entities (`map_neutral_props_atlas` / Faction Unit Atlases — `0` Entity Slots Wasted on Static `TilePacked4B` Rubble)
| # | Canonical ID | Tiles / Frame (`px`) | Atlas Scope | Simulation & Combat Role (Armor Class) |
| :-: | :--- | :-: | :--- | :--- |
| 01 | `neutral_ore_standard` | `1×1` / `64×64` | `map_neutral_props_atlas` | `Home ($36k)` / `Natural ($30k)` supply node (`3` gather slots, §4.6.A; indestructible prop) |
| 02 | `neutral_ore_rich` | `1×1` / `64×64` | `map_neutral_props_atlas` | `Contested Rich ($45k, +25% gather)` supply node (`3` gather slots; indestructible prop) |
| 03 | `tech_oil_derrick` | `2×2` / `112×112` | `map_neutral_props_atlas` | Capturable neutral economy structure (`$20/s`, `Structure_Light`) |
| 04 | `tech_data_uplink` | `2×2` / `112×112` | `map_neutral_props_atlas` | Capturable neutral sensor/telemetry relay (`Structure_Light`) |
| 05 | `neutral_bridge_span` | `2×2` seg / `112×112` | `map_neutral_props_atlas` | Destructible bridge span (`2,500 HP`, `Structure_Reinforced`) & Engineer repair target (`$500/12s`) |
| 06 | `neutral_hydro_dam` | `4×2` / `208×192` | `map_neutral_props_atlas` | Breachable hydro dam (`Structure_Reinforced`) triggering deterministic `240t` `BFS` flood wave |
| 07 | `civ_garrison_2x2` | `2×2` / `112×112` | `map_neutral_props_atlas` | Civilian building (`3` squads garrison, `5000 bps` cover DR, `ClearsCover` vulnerable, `Structure_Reinforced`) |
| 08 | `civ_garrison_3x3` | `3×3` / `160×144` | `map_neutral_props_atlas` | Urban civilian block (`3` squads garrison, `1.5x` scaled fireports, `Structure_Reinforced`) |
| 09 | `sub_salvage_crate` | `—` / `32×32` | `map_neutral_props_atlas` | Vehicle wreck drop collected by `HFS` units for cash & tier plating |
| 10 | `sub_pegasus_micro_drone` | `—` / `32×32` (`16`-dir) | `atc_units_atlas` | Autonomous micro-drone (`Light_Vehicle_Drone`) spawned by `atc_pegasus_drone_carrier` |
| 11 | `sub_eclipse_holo_decoy` | `—` / `64×64` (`16`-dir) | `hfs_units_atlas` | Zero-damage targetable tank illusion (`200t`, `Light_Vehicle_Drone`) from `hfs_eclipse_holo_tank` |
| 12 | `sub_eclipse_loiter_warhead` | `—` / `32×32` (`16`-dir) | `hfs_units_atlas` | Targetable loitering SW warhead (`Aircraft_Light_Air`, `CIWS`/`EMP` interceptable up to `-45%`) |
| 13 | `sub_cluster_mine` | `—` / `32×32` | `map_neutral_props_atlas` | Stealthed mine for `VID Cluster_Mine_Drop` & `Perimeter_Minefield` upgrade |
| 14 | `sub_airborne_dropship` | `—` / `80×80` (`16`-dir) | `atc_units_atlas` | `High-Alt` targetable transport aircraft (`Aircraft_Light_Air`) for `ATC HighAlt_Airborne_Drop` |

### Superweapons, Commando Heroes, `9` Doctrines, `9` Sub-Commanders, Building Upgrades & General Powers
- **Superweapons (`Limit 1`, `$4,500`, `240s`, `<=45%` mitigation — calibrated at `~2,625–2,722` direct dmg vs `Structure_Reinforced` so NO Superweapon one-shots a full-HP `3,500 HP` HQ or `3,200 HP` Superweapon)**:
  - `ATC` **`atc_solaris_orbital_lance`**: `SweepingBeam` (`3.0s`, `6t` line, `2,200` `Helion_Arc_Energy` [`2,640` vs `Structure_Reinforced`] + `70t` `EMP`; `Bastion/Shroud` domes attenuate DPS `-40%`).
  - `VID` **`vid_tremor_siege_salvo`**: `StaggeredSalvo` (`3` cruise warheads × `550` = **`1,650`** `Artillery_HE_Siege` [`2,722` impact vs `Structure_Reinforced` + `240t` `HazmatZone` burn capped at `<= 300` total vs `Structure_Reinforced`, keeping full impact+DoT `<= 3,022 < 3,200 HP`], `8t` radius; `CIWS/SAM` intercepts up to `1` warhead = `-33%`).
  - `HFS` **`hfs_eclipse_tectonic_swarm`**: `SpawnLoiterers` (seismic breach + `12` `sub_eclipse_loiter_warhead` entities, `7t` radius, `2,100` mixed dmg [`~2,625` vs `Structure_Reinforced`] + `80t` `EMP`; `CIWS/EMP` shoots down warheads up to `-45%`).
- **`3` Commando Heroes (`#05`, Limit 1, T3 Barracks, Crush-Immune, `2` Native Weapons + Active Ability)**:
  - `atc_cmdr_solis`: W1 `Precision Helion Carbine` (`Helion_Arc_Energy`), W2 `Micro-SAM Pod` (`Flak_SAM_AA` `Low+High`); Active **`Orbital_Laser_Designator`** (`240t` CD, calls pinpoint beam `450` `Helion_Arc_Energy` + `50t` `EMP` at `10t` range).
  - `vid_marshal_volkov`: W1 `Heavy Autocannon` (`AutoCannon_CIWS`), W2 `Portable Arc-ATGM` (`ATGM_TopAttack`); Active **`Iron_Bastion_Stim`** (`240t` CD, `120t` aura granting self + allied infantry within `6t` `-3500 bps` damage taken & `+2000 bps` RoF).
  - `hfs_zero_trace`: W1 `Suppressed Flechette SMG` (`SmallArms_MG`), W2 `EMP Breach Charge` (`Artillery_HE_Siege` vs structures); Active **`Phase_Cloak_Sabotage`** (`240t` CD, `100t` mobile cloak + next structure sabotage triggers `InfiltrateTag` or `600` demo damage).
- **`BuildingTag` Infiltration**: `Power` -> `Total Blackout` (`350t`, `-15°` droop); `Refinery` -> `25%` cash steal (`$2,000` cap); `Superweapon` -> `-90s` (`1,800t`) rewind; `Production` -> `+1` Veteran rank (`120s`); `StrategyCenter` -> `20s` full reveal + XP.
- **`9` Doctrines (`Pick 1` at Strategy Center, `$1,200`, `600t` = `30s`)**:
  - `ATC`: **`Optic_Overdrive`** (`+1500 bps` range & `+1000 bps` DPS on `Helion_Arc_Energy`, `+1` `BeamCascade` hop), **`Drone_Mesh_Link`** (`+2000 bps` UAV/FPV/micro-drone HP, `+2t` sight, `-1500 bps` DroneHub build time), **`Rapid_Airlift`** (`-2500 bps` Strike Jet rearm ticks, `+3000 bps` Airfield repair aura, `-2000 bps` `HighAlt_Airborne_Drop` CD).
  - `VID`: **`Reactive_Glacis`** (`-1500 bps` frontal damage taken on `Heavy_Armor` -> `8500 bps`), **`Siege_Calibration`** (`+1500 bps` splash radius & `+1000 bps` range on `Artillery_HE_Siege`/`Thermobaric_Hazmat`), **`Grid_Overclock`** (`+1` `ChainJump` hop, `+2000 bps` Power Plant output, `-2500 bps` Overcharge self-wear).
  - `HFS`: **`Subterranean_Logistics`** (`hfs_tbm_tunnel_hub` pocket `12 -> 16` slots, exit throttle `12t -> 8t`, `+30 HP/s` tunnel heal), **`Scrap_Metallurgy`** (`+2500 bps` Salvage cash & `+1` armor plating tier up to `+2000 bps` max HP), **`Ghost_Frequency`** (firing cloak reveal `60t -> 40t` and `+2t` `EW_Jam`/detector radius).
- **`9` Sub-Commanders (All Global/Category Modifiers Strictly Within `[8500, 11500]` bps)**:
  - `atc_vance_air_drone`: Air/Drone cost `9000 bps`, Air/Drone speed `11000 bps`, Heavy Ground HP `9000 bps`.
  - `atc_sterling_helion_def`: Defense & Helion DPS `11200 bps`, Structure HP `11000 bps`, Vehicle speed `9200 bps`.
  - `atc_kael_specops`: Infantry/Recon speed & sight `11200 bps`, Stealth unit cost `9000 bps`, Tier-3 Ground HP `9000 bps`.
  - `vid_kozlov_heavy_air`: Heavy Armor & Air-Cruiser HP `11200 bps`, `Low-Alt` Air cost `9200 bps`, Light Vehicle & Infantry cost `11000 bps`.
  - `vid_morozova_thermo_siege`: Siege & Thermobaric DPS `11500 bps`, `HazmatZone` duration `11500 bps`, Aircraft cost `11200 bps`.
  - `vid_chen_arc_emp`: `Helion_Arc_Energy`/`EMP` RoF `11200 bps`, Power Plant output `11500 bps`, `AT_Kinetic_AP` DPS `9200 bps`.
  - `hfs_rook_tunnel_swarm`: `TunnelHub` drill speed `11500 bps`, Infantry & `FPV` cost `9000 bps`, Heavy Armor cost `11200 bps`.
  - `hfs_nyx_ew_chameleon`: `EW`/Stealth unit cost `9000 bps`, `EW_Jam`/`Detect` radius `11500 bps`, Base Defense HP `9000 bps`.
  - `hfs_kestrel_breach_hazmat`: `SelfDetonate`/`Thermobaric_Hazmat` DPS `11500 bps`, `Salvage` cash yield `11500 bps`, `High-Alt` Air cost `11500 bps`.
- **`3` Building Upgrades (`CommandOpcode::BuyBuildingUpgrade = 21`)**:
  - **`Perimeter_Minefield`** (`$400`, `160t`, on `Command HQ`/`Refinery`/`War Factory`/`Superweapon`): deploys `6` `sub_cluster_mine` around perimeter (re-armable `600t` CD).
  - **`Fortified_Masonry`** (`$500`, `180t`, on `Bunker`/`Anti-Armor Turret`/`Command HQ`): `+2500 bps` max HP & `+1500 bps` bunker garrison DR (`5000 -> 6500 bps`).
  - **`Sensor_Mast_Extension`** (`$350`, `140t`, on `Command HQ`/`Drone/EW Hub`/`SAM EMCON Site`): `+3t` sight/radar radius & `Detect(8t)` stealth detection.
- **`3`-Tier Commander XP Powers (`Max 5 XP`, unlocked via `CommandOpcode::UnlockGeneralPower = 29`, cast via `CastGeneralPower = 23`, live `Visual`/`UAV` required)**: T1 (`1 pt`, `1,800t`): `Tactical_Recon_Sweep`, `Field_Repair_Drones`; T2 (`2 pts`, `3,000t`): `ATC Precision_Glide_Strike`, `VID Cluster_Mine_Drop`, `HFS Tunnel_Ambush_Pod`; T3 (`2 pts`, `4,200t`): `ATC HighAlt_Airborne_Drop`, `VID Bastion_Overdrive_Surge`, `HFS EMP_Swarm_Overload`.

---

## 6. COLLISION-FREE TOUCH UX, `4`-LAYER AI, `4` MAPS & `7` SCENARIOS

1. **Collision-Free Touch FSM (Zero Radial-vs-Formation Overlap)**:
   - **`Tap` (`<250ms`, `<=10dp`)**: Context-smart (`Select`, `Move`, `Attack`, `Interact` transport/garrison/tunnel/bridge-repair); `Double-Tap` selects all on-screen units of same type.
   - **`Drag` (`>10dp` before `250ms`)**: Single-finger **Inertial Camera Pan** (or **Instant `0ms` Lasso** while left-thumb `Lasso` pill is held/toggled).
   - **`Long-Press` (`>=260ms`, `<=10dp`, configurable `240–380ms`)**: *No selection* -> `Lasso` box; *With selection* -> **6-Slice Radial Wheel** (`Attack-Move`, `Retreat-to-Repair`, `Attack-Ground`, `Stance`, `+ Waypoint`, `Ability / Evacuate`) committing on release at **any drag radius `>24dp`** (NEVER morphs into `DrawFormation`!).
   - **`DrawFormation` Isolated**: Left-thumb **`Form` hold-pill** + right-thumb swipe `(start -> end)`, OR **2-finger parallel drag while units are selected**, showing live slot preview markers.
   - **Collapsible Context HUD, Picking Priority & Sensor-Rate Minimap**: `<application android:appCategory="game">`, `display/window/handheld/orientation=4` (`sensorLandscape`), `screen/immersive_mode=true`, `SafeArea`, `48dp` targets, decoupled `AR RTL` vs `HUD Handedness`, bottom-right contextual drawer keeping **`>=72%` open viewport**, **strict `1. Direct Unit / Elevated Airframe Hit-Box > 2. Aircraft Ground-Projected Disc > 3. Structure Footprint / Apron` orthographic picking priority** (`Unit > Structure` + dual aircraft picking), **`1.0s` fading command confirmation lines**, and **`4–10 Hz` sensor-synced Minimap texture updates**.
2. **`4`-Layer Adaptive AI (`Slot-Staggered Cadence`), `4` Official Multi-Preset Maps & Map Editor GDExtension API**:
   - `AiCommander4Layer` (`Influence-Map Macro`, `30s Counter-Telemetry`, `Multi-Axis Combined Arms` incl. Naval/Air/Tunnels, `Micro` with `in_flight_projected_damage` Overkill Avoidance) across `5×5` difficulty/personality profiles, owning a **pre-allocated fixed-capacity `FixedAiCommandBuffer`** (`[CommandHeader; 16]` + `[u32; 512]` flat `unit_ids` arena + `16` command slice descriptors) and enforcing **Slot-Staggered AI Cadence (`((tick as u64) + (player_slot as u64)).is_multiple_of(cadence)` [`(tick + slot) % cadence == 0` without triggering Rust `1.100+` `-D clippy::manual_is_multiple_of`], `cadence >= 8` for macro/economy & tactical task evaluations)** so multiple bots in `2v2`/`4v4` matches never cluster evaluations onto a single `20 Hz` tick, maintaining **`<= 1.2 ms` local (`<= 3.0 ms` CI)** and **strictly `0` heap allocations during `step_tick`** (verified via `CountingAllocator`).
   - `OfficialMapBuilder` (`4` maps validated by `BFS` fairness `<=2` tiles & `<=5%` value + `Canonical MapHash SHA-256`, generated via `cargo xtask gen-official-maps`): `official_metro_crossing` (`192×192`, `1v1/2v2`, dual repairable bridges), `official_scorched_wadi` (`128×128`, `1v1`, dry), `official_highland_hydro_dam` (`192×192`, `1v1/2v2`, breachable hydro dam + flood basin), `official_archipelago_strait` (`256×256`, `2v2/4v4`, full land/air/sea).
   - **`IronHorizonMapEditorBridge` (`crates/sim_bridge_gdext/`, `M10b`)**: Exposes native Rust `TilePacked4B` editing (`create_blank_map`, `load_map_json`, `apply_tile_delta_batch`, `apply_symmetry_mirror`), live `BfsMapFairnessValidator` (`validate_bfs_fairness`), `LZ4` + `SHA-256` `CanonicalMapHasher` export (`export_lz4_map_json <= 256 KB`), and `1-Tap Playtest` (`launch_playtest_match`) to `map_editor_controller.gd`.
3. **Deterministic `ScenarioRunner` & `7` Complete Scenarios**:
   - Pure-integer triggers (`TickReached`, `AreaEntered`, `EntityCountBelow`, `BuildingDestroyedOrCaptured`, `CashReached`) & actions (`SpawnUnits`, `RevealZone`, `PlayTacComCue`, `SetObjectiveState`, `GrantGeneralPower`, `HighlightHudControl`, `EndMatch`), serialized in `Lz4Snapshot` (disabling the Skirmish/Ranked Stalemate Detector by default unless explicitly enabled by scenario JSON, while keeping AI opponents on `Slot-Staggered AI Cadence`).
   - Scenarios: `tutorial_00.json`, `camp_atc_01.json`, `camp_vid_01.json`, `camp_hfs_01.json`, `chal_air_bastion.json`, `chal_iron_juggernaut.json`, `chal_swarm_frontier.json`.

---

## 7. HARDENED `10 HZ` LOCKSTEP, PASSIVE SPECTATORS, SPARSE REPLAYS, LOCAL DOCKER STACK & FAIL-CLOSED SECURITY

1. **3-Mode Unified `MatchTransport` (`crates/sim_bridge_gdext/src/net/match_transport.rs` — Zero Net Code in `core_sim`, Shared `crates/wire_protocol`), `Passive Spectator Mode`, `2-Stage Lag UX` & `Sparse Replays`**:
   - **`LocalLoopback`**: Zero-latency offline Skirmish / Campaign / Tutorial (`1` tick = `50ms`).
   - **`LanDirect`**: UDP broadcast discovery + direct `TCP_NODELAY` Lockstep (`1` turn = `100ms`, honoring `passive_mode` barrier exclusion & `2-Stage Lag UX` thresholds).
   - **`WssRelay`**: `WSS/TLS 1.3 (TCP_NODELAY)`, `2 MB` Godot `WebSocketPeer` buffers, `32 KB` `SNAPSHOT_CHUNK` framing, `10 Hz` turns (`100–300ms` dynamic `delayChangeEffectiveTurnId`), enforced per-player turn limits (**`<= 16 cmds/turn` AND `<= 2048 bytes/turn`** on `10 Hz` turn command batches via shared `#![no_std]` `crates/wire_protocol`, preventing 4v4 bandwidth amplification DoS with zero wire-format duplication between client and server). All relay control & snapshot messages (`HASH_CHECKPOINT`, `SNAPSHOT_UPLOAD_REQ`, `SNAPSHOT_CHUNK`, `SNAPSHOT_HASH_MISMATCH`, `PLAYER_ELIMINATED`, `PEER_NET_TELEMETRY`, `MATCH_ENDED`) are **transport-level relay envelope messages (`crates/relay_server_rs/src/protocol/`)**, strictly separate from the `30` `core_sim` `CommandOpcode`s (`MAX_PLAYER_TURN_BYTES = 2048` applies strictly to `10 Hz` player turn command batches, never to server-requested `32 KB` snapshot chunks!). Local WSS integration tests use `scripts/gen_dev_tls_cert.sh` / pure-Rust test CA (`rcgen` `default-features = false` + `rustls`, zero `ring`/`aws-lc-rs` C deps) injected via `TLSOptions.client(dev_ca)` (never disabling TLS verification in production!).
   - **`Passive Spectator Mode` (`passive_mode` in `relay_server_rs` & `MatchTransport`)**: Dedicated Custom-room Observers (from Turn `0`) AND mid-match defeated players who stay to watch (`Surrender` committed OR **unanimous `PLAYER_ELIMINATED(slot, turn_id)` consensus across all OTHER active combatants `active_combatants \ {slot}` while `>= 2` opposing teams remain alive** — preventing BOTH an eliminated griefer from self-vetoing their `passive_mode` transition AND any single opponent from spoof-kicking a live player; when `< 2` opposing teams remain alive, elimination ends the match via terminal `MATCH_ENDED`) transition **immediately to `passive_mode`** starting at `effective_passive_turn`: they continue receiving the live `10 Hz` turn broadcast stream (with `relay_server_rs` synthesizing canonical `0`-command slices for `passive_mode` slots so all peers & `verifier_rs` share a 100% identical turn transcript), **without ever being waited on at the `Lockstep Turn Barrier`** (zero `Slow-Peer`/`Grief-Pause` stalls caused by spectators!) and with **strict server rejection of all gameplay `CommandOpcode`s, pause toggles, `HASH_CHECKPOINT` consensus votes, and `SNAPSHOT_UPLOAD`s** (defeated players in `2v2`/`4v4` remain restricted to allied `SensorGrid4Hz` FoW while `>= 1` teammate is still alive to prevent voice-chat ghosting).
   - **`2-Stage Network Lag UX`**: When waiting on an **unpaused** Lockstep Turn Barrier (never triggered during `LocalLoopback` or an active `CommandOpcode::PauseOrResume` tactical pause!), `< 1000 ms` stalls stay silent; **`>= 1000 ms`** displays a subtle non-blocking HUD lag indicator in `hud_controller.gd`; **`>= 2000 ms`** opens the detailed **`ConnectionInfo` overlay** in `hud_controller.gd` displaying per-peer `RTT` (`ms`), stalling peer flag, and remaining `Slow-Peer` (`10s`) / `Reconnect` (`60s`) timeout budget, auto-hiding immediately once the turn resolves.
   - **Sparse Replays (`Skip NoOp-Only Turns`) & `<= 8 ms` Fast-Forward Frame Budget (`M10b`)**: Versioned replay files omit `0`-command / `NoOp`-only turns completely (recording `(turn_id, non_noop_cmds)` + `total_turn_count` + `HashCheckpoint`s so unrecorded & trailing turns — including end-of-match projectile flight or `StalemateDraw` windows — step `&[]` deterministically with 100% bit-exact `SplitSubHashes` parity), while `2x / 4x / 8x` replay fast-forward inside `sim_bridge_gdext` / `replay_and_save_manager.gd` guarantees **`>= 1` tick minimum forward progress per due frame** and enforces a **`<= 8 ms` (`8,000 us`) wall-clock cap on additional fast-forward ticks per render frame** (clamping residual accumulator debt with zero wall-clock calls inside `core_sim`!) to keep `60 FPS` rendering and touch UI responsive.
2. **`HashCheckpoint`-Verified Tamper-Proof Reconnect & Client+Server Periodic `Lz4Snapshot` Retention**:
   - **Exact Turn/Checkpoint Cadence & Dual Retention (Clients + Server)**:
     - Lockstep Turn `k` applies commands at SimTick `2*k` (and empty command slice on SimTick `2*k + 1`). Every `100` turns (`T = 0, 100, 200, ...`, including **Turn `0` post-init `HashCheckpoint[0]`**!), all active peers compute `compute_hashes().world` at **`current_tick() == 2*T`** (immediately after SimTick `2*T - 1` completes and before Turn `T` executes; `current_tick() == 0` for `T = 0`), send the `8`-byte hash to `relay_server_rs` to establish a **Server-Certified Consensus `HashCheckpoint[T]`**, AND **every active client captures & retains a `2`-slot ring buffer of `Lz4Snapshot`s synchronized with `HashCheckpoint[T]`** (so any elected donor always holds the exact `Lz4Snapshot` matching `HashCheckpoint[T]` even after advancing past `T`).
     - **Server-Side Periodic `Lz4Snapshot` Ring Buffer & Full Turn-Log Retention (`crates/relay_server_rs`)**: Upon unanimous consensus for each `HashCheckpoint[T]` (`T = 0, 100, 200, ...`), `relay_server_rs` (`tokio` + `axum`/`tokio-tungstenite` + pure-Rust `rustls`/`tokio-rustls` [`default-features = false` + `rustls-rustcrypto`/`rustls-pure` `CryptoProvider`, disabling `aws-lc-rs`/`ring` for `0` OpenSSL/C in `cargo tree -e all`] + `tokio-postgres`/`sqlx`) sends a server-authorized `SNAPSHOT_UPLOAD_REQ(turn_T)` to **`1` elected active peer** (lowest-RTT with round-robin uploader rotation across consecutive checkpoints so the `2` ring-buffer slots diversify across distinct peers, failing over on timeout/oversize) to upload the `32 KB`-chunked `Lz4Snapshot[T]` (strictly bounded by **`ws_snapshot_max_bytes = 1,048,576` B (`1 MiB`) / `<= 32` chunks**; **unsolicited uploads from non-elected peers or stale turns MUST be dropped immediately**!). `relay_server_rs` retains `(turn_T, HashCheckpoint[T], uploader_slot, lz4_bytes)` in a per-room **`2`-slot bounded ring buffer (`<= 2 MiB`/room)** AND retains the compact **full match turn command log (`Turn 0 .. T_now`) + initial match metadata + `HashCheckpoint[0..T]`** through `MATCH_ENDED` (freed on room close once any pending verification finishes) so BOTH **checkpoint-resumed `verifier_rs` arbitration / Turn-0 fallback** AND **server-cached reconnect fallback** always have complete history!
   - **Reconnect Edge Cases (Pre-Turn-100, Standard + Server-Cached Fallback, End-of-Match)**:
     - *Disconnect before Turn `100`*: Reconnects cleanly via `<15s` pure Delta turn-log replay from `T_last_acked`, or `<=60s` Snapshot reconnect from **`HashCheckpoint[0]`** (from donor or server-retained `Lz4Snapshot[0]`) + live turn replay `0..T_now`.
     - *Standard Reconnect (`T >= 100`) & Server-Cached Fallback*: Lowest-RTT active donor streams its client-retained `32 KB`-chunked `Lz4Snapshot` for `T`; if the donor disconnects, stalls, or fails hash verification (or if peers drop concurrently within the `60s` grace window), `relay_server_rs` automatically fails over to an alternate active donor or streams its **server-retained `Lz4Snapshot[T]`** directly. In **all** paths (donor OR server-cached), the reconnecting client verifies **`current_tick() == 2*T && compute_hashes().world == HashCheckpoint[T]`** before resuming (neutralizing `1v1` tampered-snapshot cheating! On mismatch, the reconnecting client sends untrusted transport report `SNAPSHOT_HASH_MISMATCH`: `relay_server_rs` performs bounded failover — **`<= 2` retries per reconnect attempt** across alternate donor / server-retained slot / prior certified slot `T - 100` / `HashCheckpoint[0]` — and **NEVER issues an anti-cheat flag, Ranked penalty, or permanent snapshot eviction solely on an unverified client claim**, optionally queuing the disputed snapshot bytes for authoritative `verifier_rs` audit!) and replays buffered turns `T..T_now` at `MaxCatchUpTicksPerFrame = 8` (`60s`/`2`-pause `Grief-Pause` cap; `Slow-Peer >10s`).
     - *Disconnect at/near End-of-Match*: If `match_outcome != InProgress` occurs during disconnect/transfer, `relay_server_rs` certifies terminal `HashCheckpoint[T_end]`, cancels pending chunk transfer cleanly via `MATCH_ENDED`, and routes contested verdicts to `verifier_rs`.
3. **Isolated `verifier_rs` Subprocess Pool (`RLIMIT_CPU`/`RLIMIT_AS`), Checkpoint-Resumed Arbitration & Bug-Safe Policy**:
   - `relay_server_rs` NEVER runs untrusted match verification directly inside its async Tokio worker threads; it invokes the standalone `#![forbid(unsafe_code)]` `verifier_rs` CLI binary via an **isolated bounded Subprocess Pool** with strict OS resource limits (`RLIMIT_CPU`, `RLIMIT_AS` enforced cleanly via `prlimit` or isolated `rlimit` wrapper + wall-clock timeout), rate-limiting per player, and **early stop at the first diverging `HashCheckpoint`**.
   - **Checkpoint-Resumed Fast Verification (Avoiding Turn-0 Replays on Late-Game Desyncs)**: On desync at checkpoint `T_div`, `relay_server_rs` passes its server-retained pre-divergence `Lz4Snapshot` ring-buffer candidates (`T_base < T_div`, newest certified consensus slot first) alongside `(ruleset, map, initial_seed, HashCheckpoint log, full turn command stream 0..T_div)` to `verifier_rs`. Before trusting any candidate `Lz4Snapshot[T_base]`, **`verifier_rs` MUST load it via `read_lz4_snapshot` and prove `current_tick() == 2*T_base` AND `compute_hashes().world == HashCheckpoint[T_base]`** (matching the unanimous pre-divergence consensus hash!). Once proven, `verifier_rs` resumes directly from Turn `T_base` and replays ONLY `T_base..T_div` (`<= 100` turns / `<= 200` ticks when resuming from the immediately preceding checkpoint), eliminating Turn-0 replay bottlenecks on late-game matches. If a candidate snapshot fails deserialization or hash verification (e.g., a malicious peer uploaded a tampered checkpoint snapshot), **`verifier_rs` (as sole authoritative arbiter)** emits **`SNAPSHOT_TAMPER_DETECTED`** (with `uploader_slot` telemetry, prompting permanent eviction & anti-cheat logging) and automatically falls back to the earlier certified ring-buffer slot (uploaded by another peer via rotation) or full deterministic Turn `0` / initial-seed replay from the retained `0..T_div` command log—still stopping at the first diverging checkpoint.
   - If `H_A == H_truth && H_B != H_truth` -> `B` receives Ranked Loss + anti-cheat flag. If **`H_A != H_truth && H_B != H_truth`** -> **`NO_CONTEST`** + anonymized bug dump (never punishing innocent players for engine bugs). In default `arbitrate` mode (`relay_server_rs` `subprocess_pool`), `verifier_rs` exits `0` on valid JSON verdict emission (ignoring `IRON_HORIZON_SMOKE_FALSIFY` so production arbitration cannot be env-poisoned and never confuses `CLIENT_*_DIVERGED` with subprocess crash/`RLIMIT` kill), whereas in strict `--assert-all-match` / `--smoke-verify` CLI replay-gate mode (`M05` & `M10b`), `verifier_rs` exits `0` **only** when `verdict == ALL_MATCH` and exits non-zero (`exit != 0`) on any divergence — with mandatory **`IRON_HORIZON_SMOKE_FALSIFY=1`** (`--smoke-verify`) and `verifier_falsification_single_command_tamper` tests corrupting `1` input command (and `1` snapshot byte) to prove `exit != 0`.
4. **Compile-Time Fail-Closed Attestation & Local `postgres:16-alpine` Docker Stack**:
   - `DevMockAttestationGate` is strictly compiled only under Cargo feature **`#[cfg(feature = "dev_mock_attestation")]`** (with **`default = []`** in `crates/relay_server_rs/Cargo.toml`). Standard production builds (`cargo build --release -p relay_server_rs`) compile ONLY `PlayIntegrityAttestationGate` (**compile-time Fail-Closed**).
   - `docker-compose.yml` launches `relay_server_rs` + `verifier_rs` + **`postgres:16-alpine`** initialized with **`supabase/local_supabase_auth_shim.sql`** (creating `auth.users`, `auth.uid()`, `authenticated`, **`CREATE ROLE service_role NOLOGIN BYPASSRLS;`**, and `GRANT USAGE ON SCHEMA public TO authenticated, service_role;` + default/table DML `GRANT`s for `service_role`, matching real Supabase!) followed by sorted **`supabase/migrations/*.sql`** (`M05` ships self-contained **`000_match_verification_log.sql`** defining `match_verification_log(match_id, verdict, diverging_turn, resumed_from_checkpoint_turn, tampered_snapshot_uploaders JSONB, bug_dump_ref, created_at)` with `service_role`-only write RLS so `M05` runs independently of `M10a` and aligns 100% with `M10a` DB writes; `M10a` adds `001_profiles_and_elo.sql`, `002_ugc_maps_and_moderation.sql`, and `003_account_deletion_rpc.sql` where `request_account_deletion()` is declared **`SECURITY DEFINER SET search_path = public, auth`**).

---

## 8. NORMATIVE RUST ABI CONTRACTS (`crates/wire_protocol` & `crates/core_sim`)

### 8.1 Shared `#![no_std]` Wire Protocol (`crates/wire_protocol/src/lib.rs`)
```rust
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::float_arithmetic,
    clippy::float_cmp,
    clippy::float_cmp_const,
    clippy::lossy_float_literal
)]

pub const MAX_PLAYER_TURN_COMMANDS: u32 = 16;
pub const MAX_PLAYER_TURN_BYTES: u32 = 2048; // Hard anti-DoS cap per player per 100ms turn (4v4 safe)
pub const MAX_SELECTION_UNIT_IDS: u16 = 200;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CommandOpcode {
    #[default]
    NoOp = 0, Move = 1, AttackMove = 2, AttackEntity = 3, AttackGhostFootprint = 4,
    AttackGround = 5, DrawFormation = 6, Stop = 7, SetStance = 8, RetreatToRepair = 9,
    InteractTarget = 10, Evacuate = 11, UseUnitAbility = 12, ToggleEmcon = 13,
    ToggleOvercharge = 14, DeployOrPackMcr = 15, PlaceScaffold = 16, CancelScaffold = 17,
    SellStructure = 18, EnqueueOrCancelUnit = 19, SetRallyPoint = 20,
    BuyBuildingUpgrade = 21, ResearchDoctrine = 22, CastGeneralPower = 23,
    LaunchSuperweapon = 24, TacticalPing = 25, PauseOrResume = 26, Surrender = 27,
    PauseProduction = 28, UnlockGeneralPower = 29,
}
const _: () = assert!(core::mem::size_of::<CommandOpcode>() == 1);

impl CommandOpcode {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::NoOp), 1 => Some(Self::Move), 2 => Some(Self::AttackMove),
            3 => Some(Self::AttackEntity), 4 => Some(Self::AttackGhostFootprint),
            5 => Some(Self::AttackGround), 6 => Some(Self::DrawFormation), 7 => Some(Self::Stop),
            8 => Some(Self::SetStance), 9 => Some(Self::RetreatToRepair),
            10 => Some(Self::InteractTarget), 11 => Some(Self::Evacuate),
            12 => Some(Self::UseUnitAbility), 13 => Some(Self::ToggleEmcon),
            14 => Some(Self::ToggleOvercharge), 15 => Some(Self::DeployOrPackMcr),
            16 => Some(Self::PlaceScaffold), 17 => Some(Self::CancelScaffold),
            18 => Some(Self::SellStructure), 19 => Some(Self::EnqueueOrCancelUnit),
            20 => Some(Self::SetRallyPoint), 21 => Some(Self::BuyBuildingUpgrade),
            22 => Some(Self::ResearchDoctrine), 23 => Some(Self::CastGeneralPower),
            24 => Some(Self::LaunchSuperweapon), 25 => Some(Self::TacticalPing),
            26 => Some(Self::PauseOrResume), 27 => Some(Self::Surrender),
            28 => Some(Self::PauseProduction), 29 => Some(Self::UnlockGeneralPower),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandHeader {
    pub turn_id: u32,
    pub player_slot: u8,
    pub opcode: CommandOpcode,
    pub flags: u16,            // Bit 0: AppendWaypoint, Bit 1: PerBuildingRallyOverride / PauseToggle
    pub primary_id: u32,       // Building EntityId, Prototype HashId, Category ID, or Upgrade/Power HashId
    pub target_entity_id: u32, // Validated against (Visual | Radar) for enemy targets; else NoOp
    pub target_x_cm: i32,      // Move / PlaceScaffold / AttackGround / DrawFormation start X
    pub target_y_cm: i32,      // Move / PlaceScaffold / AttackGround / DrawFormation start Y
    pub aux_x_cm: i32,         // DrawFormation end X, PlaceScaffold facing (0..3), or queue_delta
    pub aux_y_cm: i32,         // DrawFormation end Y, Stance enum, or Ability slot
    pub sel_count: u16,        // 0..=200 selected u32 unit IDs immediately following on wire
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<CommandHeader>() == 36);

impl CommandHeader {
    pub const WIRE_BYTES: u32 = 36;

    pub fn to_le_bytes(&self) -> [u8; 36] {
        let mut out = [0_u8; 36];
        out[0..4].copy_from_slice(&self.turn_id.to_le_bytes());
        out[4] = self.player_slot;
        out[5] = self.opcode as u8;
        out[6..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.primary_id.to_le_bytes());
        out[12..16].copy_from_slice(&self.target_entity_id.to_le_bytes());
        out[16..20].copy_from_slice(&self.target_x_cm.to_le_bytes());
        out[20..24].copy_from_slice(&self.target_y_cm.to_le_bytes());
        out[24..28].copy_from_slice(&self.aux_x_cm.to_le_bytes());
        out[28..32].copy_from_slice(&self.aux_y_cm.to_le_bytes());
        out[32..34].copy_from_slice(&self.sel_count.to_le_bytes());
        out[34..36].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8; 36]) -> Option<Self> {
        let opcode = CommandOpcode::from_u8(buf[5])?;
        let sel_count = u16::from_le_bytes([buf[32], buf[33]]);
        if sel_count > MAX_SELECTION_UNIT_IDS {
            return None;
        }
        Some(Self {
            turn_id: u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            player_slot: buf[4],
            opcode,
            flags: u16::from_le_bytes([buf[6], buf[7]]),
            primary_id: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
            target_entity_id: u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]),
            target_x_cm: i32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]),
            target_y_cm: i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
            aux_x_cm: i32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]),
            aux_y_cm: i32::from_le_bytes([buf[28], buf[29], buf[30], buf[31]]),
            sel_count,
            reserved: u16::from_le_bytes([buf[34], buf[35]]),
        })
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LockstepCommandView<'a> {
    pub hdr: CommandHeader,
    pub unit_ids: &'a [u32],
}
```

### 8.2 Deterministic `#![no_std]` Simulation ABI (`crates/core_sim/src/lib.rs`)
```rust
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::float_arithmetic,
    clippy::float_cmp,
    clippy::float_cmp_const,
    clippy::lossy_float_literal
)]

extern crate alloc;

pub use wire_protocol::{
    CommandHeader, CommandOpcode, LockstepCommandView, MAX_PLAYER_TURN_BYTES,
    MAX_PLAYER_TURN_COMMANDS, MAX_SELECTION_UNIT_IDS,
};

// --- 1. Saturated Q32.32 Fixed64 (Native Rust i128/u128 + CLZ leading_zeros() Sqrt, 0 FP) ---
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fixed64 {
    pub raw: i64,
}
const _: () = assert!(core::mem::size_of::<Fixed64>() == 8);

impl Fixed64 {
    pub const ZERO: Self = Self { raw: 0 };
    pub const ONE: Self = Self { raw: 1_i64 << 32 }; // 1.0 == 1.0 World Meter (1 Tile == 3.0m)

    pub const fn from_meters(m: i32) -> Self { Self { raw: (m as i64) << 32 } }
    pub const fn from_cm(cm: i32) -> Self { Self { raw: ((cm as i64) << 32) / 100 } }
    pub const fn from_bps(bps: i32) -> Self { Self { raw: ((bps as i64) << 32) / 10_000 } }

    pub const fn mul(self, rhs: Self) -> Self {
        let neg = (self.raw < 0) ^ (rhs.raw < 0);
        let ua = self.raw.unsigned_abs() as u128;
        let ub = rhs.raw.unsigned_abs() as u128;
        let prod = (ua * ub) >> 32;
        if neg {
            if prod >= 0x8000_0000_0000_0000_u128 {
                Self { raw: i64::MIN }
            } else {
                Self { raw: (0_u64.wrapping_sub(prod as u64)) as i64 }
            }
        } else if prod > (i64::MAX as u128) {
            Self { raw: i64::MAX }
        } else {
            Self { raw: prod as i64 }
        }
    }

    pub const fn div(self, rhs: Self) -> Self {
        if rhs.raw == 0 {
            if self.raw == 0 {
                return Self::ZERO;
            }
            return Self { raw: if self.raw < 0 { i64::MIN } else { i64::MAX } };
        }
        let neg = (self.raw < 0) ^ (rhs.raw < 0);
        let ua = self.raw.unsigned_abs() as u128;
        let ub = rhs.raw.unsigned_abs() as u128;
        let q128 = (ua << 32) / ub;
        if neg {
            if q128 >= 0x8000_0000_0000_0000_u128 {
                Self { raw: i64::MIN }
            } else {
                Self { raw: (0_u64.wrapping_sub(q128 as u64)) as i64 }
            }
        } else if q128 > (i64::MAX as u128) {
            Self { raw: i64::MAX }
        } else {
            Self { raw: q128 as i64 }
        }
    }

    pub const fn sqrt(self) -> Self {
        if self.raw <= 0 {
            return Self::ZERO;
        }
        let ux = self.raw as u64;
        let mut hi = ux >> 32;
        let mut lo = ux << 32;
        let mut iters: u32 = 64;
        if hi == 0 {
            hi = lo;
            lo = 0;
            iters = 32;
        }
        let skip_pairs: u32 = hi.leading_zeros() / 2;
        if skip_pairs > 0 {
            let shift: u32 = skip_pairs * 2;
            hi = (hi << shift) | (lo >> (64 - shift));
            lo <<= shift;
            iters -= skip_pairs;
        }
        let mut rem: u64 = 0;
        let mut root: u64 = 0;
        let mut i: u32 = 0;
        while i < iters {
            rem = (rem << 2) | (hi >> 62);
            hi = (hi << 2) | (lo >> 62);
            lo <<= 2;
            let cand = (root << 2) | 1;
            root <<= 1;
            if rem >= cand {
                rem -= cand;
                root |= 1;
            }
            i += 1;
        }
        Self { raw: root as i64 }
    }
}

// --- 2. Canonical 4-Byte Packed Tile Layout + TerrainGrid Side-Tables ---
// Paired in TerrainGrid with:
//   - Per-domain clearance grids: clearance_ground[w*h], clearance_naval[w*h], clearance_amphib[w*h] (u8 0..2)
//   - Per-domain island IDs (domain_island_id): island_ground[w*h], island_naval[w*h], island_amphib[w*h] (u16; 0=impassable, O(1) reachability + r<=8 fallback)
//   - Dual-layer BridgeSpanRecord[16] (indexed by res_bridge[4..7] when has_bridge==1): deck_elev, water_elev, axis, intact, entity_id
//   - Multi-dam flood side-tables: u16 flood_wave_step[w*h], u8 flood_source_dam_id[w*h], DamBreachState[4] (no 4-bit overflow!)
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TilePacked4B {
    pub nav_elev: u8,    // [0..1] base_elev(0..3), [2..5] passability(G/N/A/Build), [6..7] deck_elev(if has_bridge) else ground_clear_hint(0..2)
    pub biome_slope: u8, // [0..2] biome_splat(0..7), [3..4] slope(0=Flat,1=Ramp,2=Cliff,3=BridgeDeck), [5..7] orient_or_var (Ramp:[5..6] N/E/S/W; Bridge:[5] N-S/E-W + [6..7] deck_delta; Flat/Cliff: var 0..7)
    pub cover_flood: u8, // [0..1] cover(None/Rubble/Bunker/Civ), [2] flood_basin, [3] flooded, [4..7] visual_wave_step_clamped(0..15)
    pub res_bridge: u8,  // [0..1] res_type(None/Std/Rich/Tech), [2] has_bridge, [3] intact, [4..7] bridge_or_struct_id(0..15)
}
const _: () = assert!(core::mem::size_of::<TilePacked4B>() == 4);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgeSpanRecord {
    pub bridge_id: u8,       // 0..15 matching TilePacked4B::res_bridge[4..7]
    pub deck_elevation: u8,  // 1..3 (ground deck layer)
    pub water_elevation: u8, // 0..2 (navigable water layer underneath)
    pub axis_and_flags: u8,  // Bit0: axis (0=N-S, 1=E-W), Bit1: intact, Bit2: water_navigable_under
    pub span_entity_id: u32, // Linked neutral_bridge_span EntityId
}
const _: () = assert!(core::mem::size_of::<BridgeSpanRecord>() == 8);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DamBreachState {
    pub dam_id: u8,        // 0..3 (supports up to 4 independent dams)
    pub is_breached: u8,   // 0=Intact, 1=Breached
    pub max_wave_step: u16, // Full u16 BFS depth (zero 4-bit overflow)
    pub breached_tick: u32, // Tick when breached (0 if intact)
    pub dam_entity_id: u32, // Linked neutral_hydro_dam EntityId
}
const _: () = assert!(core::mem::size_of::<DamBreachState>() == 12);

// --- 3. Zero-Heap-Alloc Double-Buffered Viewer-Filtered Render Extraction (v4.2 — 10 Slices) ---
// All headings are i16 centidegrees in (-18000, +18000]: 0=+X East, +9000=+Y South, +-18000=-X West, -9000=-Y North.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderEntityPacked {
    pub entity_id: u32,
    pub archetype_bucket_id: u16,
    pub owner_slot: u8,
    // flags: Bit0: FrozenGhost, Bit1: CloakedFriendly, Bit2: EmpDisabled, Bit3: LowPowerDim,
    //        Bit4: TotalBlackoutDroop, Bit5: DiscontinuousTeleport (snap interp!), Bit6: HitFlash, Bit7: TargetMarked
    pub flags: u8,
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub hull_yaw_cdeg: i16,
    pub turret_yaw_cdeg: i16,
    pub pitch_cdeg: i16,
    pub roll_cdeg: i16,
    pub hp_ratio_bps: u16,
    pub build_progress_bps: u16,
    pub squad_alive: u8,
    pub veterancy_rank: u8,
    pub anim_clip: u8,
    pub anim_frame: u8,
    // custom_state: [0..1] stance, [2] emcon_active, [3] overcharge_active,
    //               [4..5] ammo_or_cargo_tier (0..3), [6] recoil_triggered, [7] salvage_or_shield_active
    pub custom_state: u8,
    pub reserved: [u8; 3],
}
const _: () = assert!(core::mem::size_of::<RenderEntityPacked>() == 40);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderProjectilePacked {
    pub projectile_id: u32,
    pub weapon_archetype_id: u16,
    pub owner_slot: u8,
    pub flags: u8, // Bit0: HighAltOrdnance, Bit1: Interceptable, Bit2: BallisticArc, Bit3: BeamActive
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub yaw_cdeg: i16,
    pub pitch_cdeg: i16,
    pub intercept_hp_ratio_bps: u16,
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<RenderProjectilePacked>() == 28);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductionQueueSlot {
    pub producer_entity_id: u32,
    pub prototype_hash_id: u32,
    pub category: u8, // 0=Base, 1=Defense, 2=Infantry, 3=Vehicle, 4=Air, 5=Naval
    pub queued_count: u8,
    pub is_paused: u8,
    pub reserved: u8,
    pub progress_bps: u16,
    pub remaining_ticks: u16,
}
const _: () = assert!(core::mem::size_of::<ProductionQueueSlot>() == 16);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticalPingEvent {
    pub ping_type: u8, // 0=Attack, 1=Defend, 2=Warning, 3=Rally, 4=Superweapon
    pub owner_slot: u8,
    pub remaining_ticks: u16,
    pub x_cm: i32,
    pub y_cm: i32,
}
const _: () = assert!(core::mem::size_of::<TacticalPingEvent>() == 12);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderWaypointSegment {
    pub entity_id: u32,
    pub order_type: u8, // 0=Move, 1=AttackMove, 2=AttackTarget, 3=RetreatRepair, 4=Interact
    pub seq_index: u8,
    pub reserved: u16,
    pub x0_cm: i32,
    pub y0_cm: i32,
    pub x1_cm: i32,
    pub y1_cm: i32,
}
const _: () = assert!(core::mem::size_of::<RenderWaypointSegment>() == 24);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderRallyPoint {
    pub producer_entity_id: u32, // 0 if unified category rally point
    pub category: u8,            // 2=Infantry, 3=Vehicle, 4=Air, 5=Naval
    pub is_per_building_override: u8,
    pub reserved: u16,
    pub origin_x_cm: i32,
    pub origin_y_cm: i32,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
}
const _: () = assert!(core::mem::size_of::<RenderRallyPoint>() == 24);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioObjectiveView {
    pub objective_hash_id: u32,
    pub state: u8, // 0=Hidden, 1=Active, 2=Completed, 3=Failed
    pub is_bonus: u8,
    pub progress_current: u16,
    pub progress_target: u16,
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<ScenarioObjectiveView>() == 12);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioHudState {
    pub active_scenario_hash: u32,
    pub highlight_control_hash: u32, // 0 if none (Tutorial HUD callout)
    pub objective_count: u8,         // 0..=8
    pub reserved: [u8; 3],
    pub objectives: [ScenarioObjectiveView; 8],
}
const _: () = assert!(core::mem::size_of::<ScenarioHudState>() == 108);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SimVfxEvent {
    pub vfx_id: u16,
    pub owner_slot: u8,
    pub flags: u8,
    pub x0_cm: i32,
    pub y0_cm: i32,
    pub z0_cm: i32,
    pub x1_cm: i32,
    pub y1_cm: i32,
    pub z1_cm: i32,
}
const _: () = assert!(core::mem::size_of::<SimVfxEvent>() == 28);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SimAudioEvent {
    pub cue_id: u16,
    pub bus_id: u8,
    pub priority: u8,
    pub x_cm: i32,
    pub y_cm: i32,
    pub source_entity_id: u32,
}
const _: () = assert!(core::mem::size_of::<SimAudioEvent>() == 16);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SuperweaponTimerView {
    pub owner_slot: u8,
    pub state: u8, // 0=None, 1=Charging, 2=PausedLowPower, 3=Ready
    pub archetype_id: u16,
    pub remaining_ticks: u32,
}
const _: () = assert!(core::mem::size_of::<SuperweaponTimerView>() == 8);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectedEntityTelemetry {
    pub entity_id: u32, // 0 if none or hidden by FoW
    pub archetype_id: u16,
    pub owner_slot: u8,
    pub armor_class: u8,
    pub hp_current: i32,
    pub hp_max: i32,
    pub weapon0_id: u16,
    pub weapon1_id: u16,
    pub veterancy_rank: u8,
    pub squad_alive: u8,
    pub squad_max: u8,
    pub ammo_current: u8,
    pub ammo_max: u8,
    pub cargo_used: u8,
    pub cargo_cap: u8,
    pub stance: u8,
    pub ability_count: u8,
    pub flags: u8,
    pub ability_cooldown_ticks: [u16; 2],
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<SelectedEntityTelemetry>() == 36);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerHudTelemetry {
    pub cash: i32,
    pub power_produced: i32,
    pub power_consumed: i32,
    pub power_state: u8, // 0 = Normal, 1 = LowPower, 2 = TotalBlackout
    pub commander_xp_points: u8,
    pub active_doctrine_id: u8,
    pub unlocked_powers_mask: u8, // Bitmask of unlocked T1/T2/T3 General Powers
    pub xp_progress_pts: u32,
    pub entity_count: u16,
    pub entity_cap: u16,
    pub power_cooldown_ticks: [u16; 6],     // Remaining CD ticks per General Power slot
    pub superweapon_remaining_ticks: u32,   // Viewer's own SW countdown (convenience mirror)
    pub active_superweapon_count: u8,       // 0..=8 match-wide viewer-visible SW timers
    pub match_outcome: u8,                  // 0=InProgress, 1=Victory, 2=Defeat, 3=DrawNoContest
    pub match_end_reason: u8,               // 0=None, 1=Elimination, 2=Surrender, 3=ScenarioObjective, 4=DesyncNoContest, 5=StalemateDraw
    pub reserved: u8,
    pub anti_hide_reveal_ticks: u16,        // Countdown to 1800t anti-hide reveal if 0 completed structures
    pub stalemate_warning_ticks: u16,       // Visible 2400t (2 min) stalemate draw countdown after 6000t (5 min) inactivity (0 when inactive)
    pub superweapons: [SuperweaponTimerView; 8],
    pub selected_entity: SelectedEntityTelemetry,
}
const _: () = assert!(core::mem::size_of::<PlayerHudTelemetry>() == 148);

// Packed u32 radar_blips bit layout:
//   [0..8]   tile_x (0..511), [9..17] tile_y (0..511), [18..20] owner_slot (0..7; ignored when relation==3 Neutral so 4v4 slot 7 never collides),
//   [21..24] blip_type (0=Ground,1=Heavy,2=AirLow,3=AirHigh,4=Naval,5=Structure,6=Superweapon,7=TbmDrill,8=RadarSpoof,9=Harvester),
//   [25..26] relation (0=Self,1=Ally,2=Enemy,3=Neutral), [27] is_stealth_detected, [28..31] reserved

// Backed by two pre-allocated RenderFrameArena buffers (prev_frame, curr_frame) swapped via core::mem::swap each tick with 0 heap allocations!
#[repr(C)]
pub struct RenderFrameBuffer<'a> {
    pub tick: u32,
    pub fow_width: u16,  // Exact map width in tiles (e.g., 128, 192, 256)
    pub fow_height: u16, // Exact map height in tiles
    pub visible_entity_count: u32,
    pub projectile_count: u32,
    pub radar_blip_count: u32,
    pub vfx_event_count: u32,
    pub audio_event_count: u32,
    pub production_queue_count: u32,
    pub tactical_ping_count: u32,
    pub waypoint_segment_count: u32,
    pub rally_point_count: u32,
    pub hud: PlayerHudTelemetry,
    pub scenario_hud: ScenarioHudState,
    pub entities: &'a mut [RenderEntityPacked],          // Pre-allocated capacity: 1024 (live + frozen ghosts)
    pub projectiles: &'a mut [RenderProjectilePacked],   // Pre-allocated capacity: 384 (interpolated missiles/shells)
    pub radar_blips: &'a mut [u32],                      // Pre-allocated capacity: 600 (packed bit layout above)
    pub fow_r8_grid: &'a mut [u8],                       // Pre-allocated capacity: fow_width * fow_height (0/128/255)
    pub vfx_events: &'a mut [SimVfxEvent],               // Pre-allocated capacity: 512
    pub audio_events: &'a mut [SimAudioEvent],           // Pre-allocated capacity: 128
    pub production_queues: &'a mut [ProductionQueueSlot], // Pre-allocated capacity: 32
    pub tactical_pings: &'a mut [TacticalPingEvent],     // Pre-allocated capacity: 16
    pub waypoint_segments: &'a mut [RenderWaypointSegment], // Pre-allocated capacity: 256
    pub rally_points: &'a mut [RenderRallyPoint],        // Pre-allocated capacity: 32
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SplitSubHashes {
    pub world: u64,
    pub entities: u64,
    pub economy: u64,
    pub projectiles: u64,
    pub sensors: u64,
    pub prng: u64,
    pub terrain: u64,
}
const _: () = assert!(core::mem::size_of::<SplitSubHashes>() == 56);

pub trait SimulationWorld {
    fn current_tick(&self) -> u32;
    fn map_width(&self) -> u16;
    fn map_height(&self) -> u16;
    fn terrain_tiles(&self) -> &[TilePacked4B];
    fn bridge_spans(&self) -> &[BridgeSpanRecord];
    fn dam_breach_states(&self) -> &[DamBreachState];
    fn chunk_terrain_version(&self, chunk_x: u16, chunk_y: u16) -> u32;
    /// Packs each dirty chunk coordinate as `((chunk_y as u32) << 16) | (chunk_x as u32)`; 0 heap allocs.
    fn copy_dirty_chunks(&self, out_chunk_coords: &mut [u32], since_tick: u32) -> u32;
    fn step_tick(&mut self, turn_cmds: &[LockstepCommandView<'_>]);
    fn extract_render_state(&self, viewer_slot: u8, out: &mut RenderFrameBuffer<'_>, inspected_entity_id: u32);
    fn compute_hashes(&self) -> SplitSubHashes;
    fn write_lz4_snapshot(&self, dst: &mut [u8]) -> u32;
    fn read_lz4_snapshot(&mut self, src: &[u8]) -> bool;
}
```

### 8.3 Zero-Allocation Test Harness (`crates/core_sim/tests/common/counting_alloc.rs`)
Placed strictly in integration test binaries (`crates/core_sim/tests/`, separate compilation units from `crates/core_sim/src/lib.rs`) so `crates/core_sim` preserves 100% `#![no_std]` + `#![forbid(unsafe_code)]` while proving **`0` `alloc`/`realloc` calls** during `step_tick`, `extract_render_state`, and `copy_dirty_chunks`:
```rust
use core::alloc::{GlobalAlloc, Layout};
use core::sync::atomic::{AtomicU64, Ordering};
use std::alloc::System;

pub struct CountingAllocator {
    alloc_calls: AtomicU64,
    realloc_calls: AtomicU64,
}

impl CountingAllocator {
    pub const fn new() -> Self {
        Self { alloc_calls: AtomicU64::new(0), realloc_calls: AtomicU64::new(0) }
    }
    pub fn reset(&self) {
        self.alloc_calls.store(0, Ordering::SeqCst);
        self.realloc_calls.store(0, Ordering::SeqCst);
    }
    pub fn total_alloc_ops(&self) -> u64 {
        self.alloc_calls.load(Ordering::SeqCst) + self.realloc_calls.load(Ordering::SeqCst)
    }
}

impl Default for CountingAllocator {
    fn default() -> Self { Self::new() }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.alloc_calls.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        self.realloc_calls.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}
```

### 8.4 Dev-Only Diagnostic Frame Inspector (`crates/sim_bridge_gdext`, `#[cfg(feature = "dev_inspector")]`)
Compiled **exclusively** inside `crates/sim_bridge_gdext` behind a non-default Cargo feature (`[features] default = []`, `dev_inspector = []` in `crates/sim_bridge_gdext/Cargo.toml` — **`100%` excluded from default production/Android PAD release builds and `100%` absent from `crates/core_sim`**):
- Exposes `dump_dev_frame_inspection_json(&self) -> GString` on `IronHorizonSimBridge` (via a `#[cfg(feature = "dev_inspector")]` module + `#[godot_api(secondary)]` `impl` block so default builds omit both the GDExtension ClassDB binding and all inspector formatting code).
- Assembles an instantaneous structured JSON diagnostic snapshot directly inside Rust (**`0` `GDScript` per-unit or per-`MultiMesh` loops!**) containing:
  1. `tick` (`u32` `SimulationWorld::current_tick()`) and `fow_dimensions` (`[fow_width, fow_height]`).
  2. `split_sub_hashes` (`world`, `entities`, `economy`, `projectiles`, `sensors`, `prng`, `terrain` from `SimulationWorld::compute_hashes()`, formatted as lossless `16`-char lowercase hex strings `"0x{:016x}"` so JSON parsers never truncate `64`-bit digests to `53`-bit `f64`).
  3. `render_frame_slice_counts`: populated length vs fixed slice capacity across all **`10` `RenderFrameBuffer` slices** (`entities[<=1024]`, `projectiles[<=384]`, `radar_blips[<=600]`, `fow_r8_grid[fow_w*fow_h]`, `vfx_events[<=512]`, `audio_events[<=128]`, `production_queues[<=32]`, `tactical_pings[<=16]`, `waypoint_segments[<=256]`, `rally_points[<=32]`).
  4. `multimesh_pools`: per-atlas/bucket `visible_instance_count` vs pre-allocated `allocated_capacity` (`2048` Hull, `600` Turret, `256` Buildings, `256` Naval, `384` Neutral, `384` Projectiles, tactical overlays, and `M09b` `512/512/128` 3-bucket VFX) + `loaded_in_vram: bool`.
  5. `rendering_server_stats`: `total_draw_calls_in_frame`, `total_primitives_in_frame`, `total_objects_in_frame`, `video_mem_used_bytes`, `texture_mem_used_bytes`, `buffer_mem_used_bytes`, and active renderer backend (`vulkan_mobile` vs `gles3`).

---

## 9. REPOSITORY LAYOUT & 3-WAVE / `19`-SUB-SESSION EXECUTION GRAPH

```text
RTSGame/
├── .gitignore                      # Protects .env, target/ (incl. target/smoke_reports/* visual receipts, keeps Cargo.lock!), .godot/, *.import, *.apk/*.aab/*.apks/*.keystore, node_modules/
├── rust-toolchain.toml             # Pins stable Rust + rustfmt, clippy, llvm-tools-preview + x86_64/aarch64 Android targets
├── Cargo.toml & Cargo.lock         # Unified Rust Cargo Workspace (Edition 2024; Cargo.lock committed for deterministic builds)
├── .cargo/config.toml              # Defines `cargo xtask` alias & workspace target flags
├── README.md                       # Quickstart & 3-Wave / 19-Sub-Session Execution Index (19 clean commits)
├── AGENTS.md                       # Agent Constitution (v4.2 Non-Negotiable Rules, Anti-Fabrication Gate Law & Commit Discipline)
├── docs/SPEC.md                    # This normative v4.2 Specification
├── prompts/M01..M10_*.md           # 10 milestone execution prompts (3 Waves / 19 Sub-Sessions)
├── scripts/preflight_env.sh        # Thin shell wrapper checking rustc/cargo/clippy/llvm-objdump, Godot, xvfb-run/Mesa, optional cargo-ndk/NDK/JDK/Docker
├── .github/workflows/ci.yml        # check-architecture (<1s), 3-part Zero-FP + --self-test falsification probes, x64==arm64 cargo test, xvfb-run lavapipe/llvmpipe >=60f visual receipts & parity, 2-tier AI balance, relay_server_rs, 16KB/PAD gates
├── crates/
│   ├── wire_protocol/              # #![no_std] + #![forbid(unsafe_code)] shared CommandOpcode(30), CommandHeader(36B), LE wire codec (0 client/server duplication)
│   ├── core_sim/                   # #![no_std] + alloc + #![forbid(unsafe_code)] deterministic engine (lz4_flex, xxhash-rust, Fixed64 i128/u128, ECS, traits, nav, AI, scenarios) + tests/ (CountingAllocator)
│   ├── sim_bridge_gdext/           # godot-rust (gdext api-4-4) cdylib (IronHorizonSimBridge, net/match_transport.rs, GreyboxPixelAtlasFactory, TerrainChunkBuilder, VFX, IronHorizonMapEditorBridge, #[cfg(feature = "dev_inspector")] Frame Inspector)
│   ├── verifier_rs/                # #![forbid(unsafe_code)] standalone CLI arbiter (checkpoint-resumed from verified Lz4Snapshot[T_base] or Turn 0 + falsification probe)
│   ├── relay_server_rs/            # Async Rust WSS/TLS 1.3 (tokio + axum/tokio-tungstenite + pure rustls + sqlx/tokio-postgres, RLIMIT verifier_rs pool, #[cfg(feature = "dev_mock_attestation")])
│   └── xtask/                      # #![forbid(unsafe_code)] unified Rust CLI: check-architecture (<1s), check-determinism (syn AST), check-zero-fp-obj (llvm-objdump), validate-ruleset (--self-test probes), gen-official-maps, pixel-bake (.vox + 5-slot modular infantry/hero 128f rig + pixelfx vfx_flipbook_atlas), pack-pad
├── android_plugin_kotlin/          # Minimal Godot v2 Kotlin Android Plugin (.aar with compileOnly Godot lib: Thermal SDK>=29 + Play Integrity)
├── godot_client/                   # Godot 4.4.1-stable 2.5D 30° Dimetric project (Vulkan Mobile + GLES3 fallback, GDShaders, res:// ASTC+ETC2+S3TC/BPTC & Lossless Mask, Thin GDScript UI; 0 runtime addons/pixelfx)
├── assets_raw/                     # voxels/ (primary 100% original-IP MagicaVoxel .vox models at 1 Voxel = 10 cm; 0 Universal-LPC GPL/CC-BY-SA assets), vfx_sheets/ (offline winkidney/pixelfx-godot MIT dual color+light combat flipbook sheets) & sprites/ (auxiliary pixelforge-mcp 2D icons & 64x64 terrain tilesets)
├── data/                           # asset_manifest.json, sockets_m02_tables.json (M02a), balance_matrix.json, factions/{atc,vid,hfs}.json, 4 maps, 7 scenarios, i18n
├── supabase/                       # local_supabase_auth_shim.sql (BYPASSRLS service_role) + migrations/000..003_*.sql (RLS, server-only ELO, UGC, SECURITY DEFINER Account Deletion)
└── tools/                          # pixel_bake_pipeline/ (primary .vox + vfx_flipbook_atlas bake_manifest.json & palettes_oklab.json read by `cargo xtask pixel-bake`) & pixelforge/ (auxiliary MCP sprite_presets.json for icons/tilesets)
```

### 2-Tier CI `AI-vs-AI` Balance Gate (`M07`)
- **Tier 1 (Base Factions)**: `ATC` vs `VID` vs `HFS` across all `4` official maps -> every faction win rate strictly within **`[40%, 60%]`**.
- **Tier 2 (9 Sub-Commanders)**: All `9` Sub-Commanders vs base factions and cross-faction matchups -> every Sub-Commander win rate strictly within **`[38%, 62%]`**, plus mandatory **Signature Trait Behavior Unit Tests** proving zero reskinned copy-paste units.
