# IRON HORIZON: TACTICAL COMMAND — Execution Pack (`v4.2`)

هذا المجلد يحتوي على المرجع الهندسي والتصميمي النهائي الكامل وخطة التنفيذ المحدثة (`v4.2`) المقسّمة إلى **10 معالم (`M01`–`M10`) موزعة على 3 موجات و18 جلسة فرعية مركّزة** لبناء لعبة **IRON HORIZON: TACTICAL COMMAND** (لعبة استراتيجية حربية حقيقية بمعمارية **بكسل `2.5D` ديمتري `2:1` نقي بزاوية `30.00°` وإضاءة Normal Map ديناميكية** على Android بـ `C++20 + Godot 4.4.1-stable Vulkan Mobile / GLES3 Fallback + Direct .apk & Play Asset Delivery <= 940 MB + Go Lockstep`).

---

## هيكل الملفات

- **[docs/SPEC.md](docs/SPEC.md)** — الوثيقة المعمارية والتصميمية المرجعية (`v4.2`) وتشمل:
  - العقود البرمجية المعيارية في C++20 (`Fixed64` المحمية بـ Saturation + `CLZ Sqrt` + `Atan2`، بنية البلاطة `TilePacked4B`، ترويسة الشبكة `CommandHeader 36B` + `LockstepCommandView` بـ `28` Opcode و`sel_count <= 200`، وعقد `RenderFrameBuffer` المكتمل بـ `Zero Heap Allocation per Tick` شاملاً `projectiles[384]` و`production_queues[32]` و`tactical_pings[16]` و`scenario_hud` وعلم `Bit4: TotalBlackoutDroop`).
  - بوابة منع الفاصلة العائمة الثلاثية (**3-Part Zero-FP Gate**): `tools/check_determinism_ast.py` + علم المترجم `-mgeneral-regs-only` على هدف `core_sim` (مع عزل `third_party/{lz4,xxhash}`) وفحص `objdump` في CI + `clang-tidy -Werror`.
  - معمارية العرض **`2.5D` True `2:1` Dimetric Pixel Art (`30.00°` Pitch)**: كاميرا متعامدة `3000 cdeg` داخل `Node3D` مع Hardware `Z-Buffer`، و`10` أطالس مجمّعة بخوارزمية `Shelf-Packing` ومحمّلة حسب الفصائل المشاركة والخريطة (**Match-Scoped** لتوفير `33%` VRAM في `1v1`) مع جدول **`FORMAT_RGBA8` `FrameRect LUT` (`2048×2`)** واستيراد `res://` مزدوج (`ASTC 4×4 + ETC2`) لـ `Diffuse/Normal` وصيغة غير فاقدة لـ `Mask`، وإطارات مبانٍ غير مقصوصة (`64×64` حتى `208×192`)، بميزانية **`<= 140` Draw Calls و`< 256 MB` VRAM** (`Mid`) و**`<= 940 MB` PAD**.
  - **القائمة المغلقة الكاملة لـ `149/149` كياناً** (`87` وحدة فصائلية + `48` مبنى فصائلياً + `14` كياناً محايداً/فرعياً قابلاً للاستهداف دون إهدار مقاعد على الأنقاض الثابتة) + جداول **`data/sockets_m02_tables.json`** الموحّدة حول مركز الكيان `[0, 0, 0]`.
  - قواعد الكهرباء على مستويين (`Low Power` مقابل `Total Blackout`)، قواعد التخفي الدقيقة، الطيران (`OrphanLoiter` و`CIWS` ضد ذخائر `High-Alt`)، أنفاق `HFS` الأمامية (`14s` حفر + سعة `12` وزناً)، نظام `SetRallyPoint` الهجين، ومعمارية الشبكة (`IMatchTransport` + `HashCheckpoint` + `verifier_cpp` Subprocess Pool بلا `cgo` + `postgres:16-alpine` + Fail-Closed `//go:build dev_mock_attestation`).
- **[AGENTS.md](AGENTS.md)** — دستور الوكيل البرمجي (`v4.2`) الذي يثبّت الثوابت المعمارية غير القابلة للتفاوض وانضباط جلسة/التزام `git commit`.
- **[.mcp.json](.mcp.json)** و**[tools/pixelforge/README.md](tools/pixelforge/README.md)** — إعداد خادم **`pixelforge-mcp`** وقوالب المقاسات والألوان (`tools/pixelforge/sprite_presets.json`) لتوليد سبرايتات البكسل وبلاطات التضاريس المتوافقة مع `2.5D` (`16 px = 1.0m`) عبر Gemini قبل إدخالها في `tools/pixel_bake_pipeline/`.
- **`prompts/M01..M10_*.md`** — `10` ملفات تنفيذية نظيفة (تتضمن النسختين [M03_godot_25d_pixel_desktop_slice.md](prompts/M03_godot_25d_pixel_desktop_slice.md) و[M09_vfx_audio_pixel_pipeline.md](prompts/M09_vfx_audio_pixel_pipeline.md))، ويحوي كل معلم متعدد الجلسات تقسيماً داخلياً صريحاً يطابق جدول الجلسات الفرعية الـ `18` أدناه.

---

## تسلسل التنفيذ المعتمد (`v4.2` — 3 موجات / 18 جلسة فرعية)

يؤخّر هذا التسلسل خوادم اللعب الجماعي (`M05`) إلى الموجة 3 بعد إثبات متعة اللعبة وسلاستها فعلياً على هاتف أندرويد حقيقي في الموجة 1، ويفكّك المعالم المكتظة إلى جلسات فرعية مركّزة مع **`git commit` إلزامي بعد اجتياز بوابة كل جلسة**:

| الموجة | الجلسة الفرعية | الملف المرجعي | نطاق الجلسة المركّز وبوابة العبور الإلزامية (`git commit` بعد كل جلسة) |
| :--- | :-: | :--- | :--- |
| الموجة 1: إثبات الحياة على الهاتف | `M01a` | [prompts/M01_core_math_terrain_nav.md](prompts/M01_core_math_terrain_nav.md) (الجزء 1) | `CMake` + `preflight_env.sh` + بوابة منع `float` (`AST` + `-mgeneral-regs-only` + `objdump`) + `Fixed64/Trig` + `PureIntJson` + `lz4/xxhash` + `LockstepWire` |
| الموجة 1 | `M01b` | [prompts/M01_core_math_terrain_nav.md](prompts/M01_core_math_terrain_nav.md) (الجزء 2) | `TilePacked4B` + `TerrainGrid` (جسور وفيضان) + `ChunkedHpaStar` + `LazyFlowField` + `RVO` + اختبار الحفظ لـ `600` وحدة (`<=3.0ms` CI / `<=1.2ms` محلي و`0` allocs) |
| الموجة 1 | `M02a` | [prompts/M02_core_combat_economy_sensors.md](prompts/M02_core_combat_economy_sensors.md) (الجزء 1) | `SparseSet/ECS` + `BalanceMatrix` + `FactionRegistry` (`"extends"`) + `sockets_m02_tables.json` (`[0,0,0]`) + الاقتصاد والطاقة + الحصاد |
| الموجة 1 | `M02b` | [prompts/M02_core_combat_economy_sensors.md](prompts/M02_core_combat_economy_sensors.md) (الجزء 2) | `SensorGrid4Hz` + `PerPlayerGhostMap` + `VisibilityCommandGate` + `Ballistics 384` + `AirfieldFSM` (`OrphanLoiter` + مدارج كاملة) |
| الموجة 1 | `M02c` | [prompts/M02_core_combat_economy_sensors.md](prompts/M02_core_combat_economy_sensors.md) (الجزء 3) | `TraitRegistry` (سمات SAGE) + `ExtractRenderState` المكتمل (`v4.2` و`0` allocs) + `vertical_slice_mini.json` + معركة `2,000` نبضة |
| الموجة 1 | `M03a` | [prompts/M03_godot_25d_pixel_desktop_slice.md](prompts/M03_godot_25d_pixel_desktop_slice.md) (الجزء 1) | تجميع `godot-cpp 4.4.1` + `IronHorizonSimBridge` + كاميرا `30.00°` `2:1` + تضاريس `TilePacked4B` + دلاء `MultiMesh` حسب الأطلس (`Match-Scoped`) |
| الموجة 1 | `M03b` | [prompts/M03_godot_25d_pixel_desktop_slice.md](prompts/M03_godot_25d_pixel_desktop_slice.md) (الجزء 2) | `GreyboxPixelAtlasFactory` + `FORMAT_RGBA8 FrameRect LUT` + شيدر البكسل (`Diffuse+Normal+Lossless Mask`) + `60 FPS FoW` + المقذوفات `384` |
| الموجة 1 | `M03c` | [prompts/M03_godot_25d_pixel_desktop_slice.md](prompts/M03_godot_25d_pixel_desktop_slice.md) (الجزء 3) | `TouchInputFSM` الخالي من التصادم + HUD متجاوب `AR RTL / EN LTR` (`>=72%` مساحة لعب) + اختبار الدخان الكامل (`Vulkan` + `GLES3` و`<=140` DC) |
| الموجة 1 | `M04` | [prompts/M04_android_ndk_kotlin_pad.md](prompts/M04_android_ndk_kotlin_pad.md) (+ بوابة هاتف) | `NDK r28b` (`16KB` ELF) + `targetSdk 36` + Kotlin `.aar` + Direct `.apk` + حزم `PAD` (`<=940 MB`) + **بوابة تثبيت ولعب حقيقي على هاتف أندرويد (15 دقيقة)** |
| الموجة 1 | `M06` | [prompts/M06_adaptive_ai_official_maps.md](prompts/M06_adaptive_ai_official_maps.md) | `OfficialMapBuilder` (`4` خرائط بـ `BFS <=2t / <=5%`) + `AiCommander4Layer` (`5×5`) + تجربة مناوشة كاملة على الهاتف |
| الموجة 2: المحتوى الفردي الكامل | `M07a` | [prompts/M07_full_87_roster_balance_gate.md](prompts/M07_full_87_roster_balance_gate.md) (الجزء 1) | تأليف حزم `149/149` كياناً (`87` وحدة + `48` مبنى + `14` محايداً/فرعياً) + اختبارات السمات الفريدة `test_signature_mechanics` |
| الموجة 2 | `M07b` | [prompts/M07_full_87_roster_balance_gate.md](prompts/M07_full_87_roster_balance_gate.md) (الجزء 2) | تشغيل بوابة التوازن `AI-vs-AI` بمستويين (`[40%,60%]` و`[38%,62%]`) مع مراجعة بشرية لتقارير المعارك |
| الموجة 2 | `M08` | [prompts/M08_scenario_runner_7_missions.md](prompts/M08_scenario_runner_7_missions.md) | `ScenarioRunner` (مربوط بـ `scenario_hud`) + `7` مهمات كاملة (`Tutorial` + `3` حملة + `3` تحديات) + اختبار Save/Reload |
| الموجة 2 | `M09a` | [prompts/M09_vfx_audio_pixel_pipeline.md](prompts/M09_vfx_audio_pixel_pipeline.md) (الجزء 1) | `bake_manifest.json` + مصنع الـ `10` أطالس المؤتمت (`Shelf-Packing` + `FORMAT_RGBA8 LUT` + مطابقة `sockets_m02_tables.json`) |
| الموجة 2 | `M09b` | [prompts/M09_vfx_audio_pixel_pipeline.md](prompts/M09_vfx_audio_pixel_pipeline.md) (الجزء 2) | مؤثرات البكسل (`3` سلال + `3` أسلحة خارقة + آثار جنازير) + محرك الصوت `Protected <=24ch` و`FoW Audio Gate` |
| الموجة 2 | `M09c` | [prompts/M09_vfx_audio_pixel_pipeline.md](prompts/M09_vfx_audio_pixel_pipeline.md) (الجزء 3) | الترجمة الكاملة `AR + EN` + `2D Tactical Codex` + اختبار ضغط `600` وحدة (`<=140` DC، `<256 MB` VRAM) |
| الموجة 3: اللعب الجماعي والإطلاق | `M05` | [prompts/M05_lockstep_relay_verifier.md](prompts/M05_lockstep_relay_verifier.md) | `IMatchTransport` الثلاثي + `relay_server_go` (`HashCheckpoint`, Fail-Closed) + `verifier_cpp` Subprocess Pool + اختبار ربط عميل فعلي |
| الموجة 3 | `M10a / M10b` | [prompts/M10_liveops_editor_replays_release.md](prompts/M10_liveops_editor_replays_release.md) | `M10a`: `Supabase` RLS/Migrations + الامتثال وحذف الحساب + اللوبي. `M10b`: محرر الخرائط (`20` تراجع) + Replays + `release_audit.sh` |

---

## دليل البدء السريع ومنهجية التنفيذ (Sub-Session Git Discipline)

1. **التحضير**: افتح المجلد `RTSGame` كـ Workspace داخل الـ Agentic IDE/CLI وتأكد من تهيئة مستودع Git (`git init`) قبل بدء التنفيذ.
2. **القراءة المرجعية**: يقرأ الوكيل تلقائياً [AGENTS.md](AGENTS.md) و[docs/SPEC.md](docs/SPEC.md) ثم ملف المعلم المطلوب (بدءاً من الجلسة الفرعية **`M01a`**).
3. **جلسة مستقلة لكل جلسة فرعية**: نفّذ جلسة فرعية واحدة فقط في كل محادثة نظيفة (مثلاً `M01a` ثم محادثة جديدة لـ `M01b`) للحفاظ على أعلى دقة هندسية ومنع تشتت السياق.
4. **بوابة القبول + `git commit`**: لا تنتقل للجلسة التالية إلا بعد نجاح جميع اختبارات القبول الآلية للجلسة الحالية وتنفيذ التزام نظيف (`git commit -m "feat(M01a): ..."`).
5. **بوابة الهاتف الحقيقي الإلزامية (`M04` Gate #5)**: بعد بناء نسخة الأندرويد في `M04`، ثبّت الـ `.apk` على هاتف أندرويد حقيقي والعب `15` دقيقة متواصلة للتحقق من سلاسة `60 FPS`، وضوح بكسل `2.5D` دون mixels، وراحة الـ `TouchInputFSM` قبل التوسع إلى الموجتين 2 و3.
6. **التدقيق النهائي (`M10b`)**: بعد إتمام جميع الجلسات الفرعية، شغّل `./scripts/release_audit.sh` للتحقق الشامل من بوابة منع الفاصلة العائمة الثلاثية، `CTest`، اختبارات Go (Fail-Closed + Mock)، اختبارات `Supabase RLS` على `postgres:16-alpine`، اختبارات Godot (`Vulkan Mobile` + `GLES3` و`<=140` DC / `<256 MB` VRAM)، وبوابة `PAD <= 940 MB` ومحاذاة `16KB ELF`.
