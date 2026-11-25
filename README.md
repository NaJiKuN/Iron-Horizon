# IRON HORIZON: TACTICAL COMMAND — Execution Pack (`v4.0`)

هذا المجلد يحتوي على المرجع الهندسي والتصميمي النهائي الكامل وخطة التنفيذ المقسّمة إلى **10 معالم مستقلة (`M01`–`M10`)** لبناء لعبة **IRON HORIZON: TACTICAL COMMAND** (لعبة استراتيجية حربية حقيقية ثلاثية الأبعاد على Android بـ `C++20 + Godot 4.4.1 Vulkan Mobile + Play Asset Delivery + Go Lockstep`).

---

## هيكل الملفات

- **[docs/SPEC.md](docs/SPEC.md)** — الوثيقة المعمارية والتصميمية المرجعية (`v4.0`) وتشمل:
  - العقود البرمجية المعيارية في C++20 (`Fixed64` المحمية بـ Saturation + `CLZ Sqrt` + `Atan2`، بنية البلاطة `TilePacked4B`، ترويسة الشبكة `CommandHeader 36B` + `LockstepCommandView` بـ `28` Opcode و `sel_count <= 200`، وواجهة `ExtractRenderState` مفلترة بضباب الحرب بـ `Zero Heap Allocation per Tick`).
  - معمارية القدرات القابلة للتركيب (`SAGE-Style Composable Traits`) — صفر `switch` صلبة للفصائل.
  - جدول القائمة المغلقة لجميع الـ **`87/87` وحدة** (`60` أساسية + `18` بديلة عبر وراثة JSON `"extends"` + `9` نماذج حصرية) + `45` مبنى + `3` أسلحة خارقة + `9` عقائد + `9` جنرالات فرعيين + شجرة التقنية + مصفوفة `7x8` الموزونة.
  - قواعد الكهرباء على مستويين (`Low Power` مقابل `Total Blackout` و `-15° Barrel Droop`)، قواعد التخفي الدقيقة، الطيران (`OrphanLoiter` وتصنيف `CIWS` ضد ذخائر `High-Alt`)، أنفاق `HFS` الأمامية (`14s` حفر + سعة `12` وزناً)، نظام `SetRallyPoint` الهجين، ومعمارية الشبكة المحلية (`IMatchTransport` + `HashCheckpoint` + `verifier_cpp` Subprocess Pool + `postgres:16-alpine` + Fail-Closed `//go:build dev_mock_attestation`).

---

## تسلسل التنفيذ المعتمد (10 معالم بدون اعتماديات دائرية)

نفّذ كل ملف في جلسة مستقلة داخل Agentic IDE/CLI (مع فتح مجلد `RTSGame` كـ Workspace) ولا تنتقل للمعلم التالي إلا بعد اجتياز **بوابة القبول الآلية (Acceptance Gate)** في نهاية كل ملف:

| # | الأولوية | ملف البرومبت | المخرج الأساسي وبوابة القبول |
| :-: | :-: | :--- | :--- |
| 01 | `P0` | [prompts/M01_core_math_terrain_nav.md](prompts/M01_core_math_terrain_nav.md) | `CMake` + `CI` + `Fixed64/Atan2` + `TilePacked4B` + `HPA*/LazyFlowField/RVO` + `Lz4Snapshot` (`<=1.2 ms`/tick) |
| 02 | `P0` | [prompts/M02_core_combat_economy_sensors.md](prompts/M02_core_combat_economy_sensors.md) | `FactionRegistry` + `Traits` + الاقتصاد + الحساسات + بوابة الرؤية + `Zero-Alloc ExtractRenderState` + `2`-Tier Power/Stealth/Air |
| 03 | `P0` | [prompts/M03_godot_vulkan_desktop_slice.md](prompts/M03_godot_vulkan_desktop_slice.md) | `godot-cpp 4.4.1` + `Vulkan Mobile` + `60 FPS FoW` + التضاريس + `GreyboxAssetFactory` + Touch FSM الخالي من التصادم + نسخة Desktop قابلة للعب |
| 04 | `P0` | [prompts/M04_android_ndk_kotlin_pad.md](prompts/M04_android_ndk_kotlin_pad.md) | `NDK r28b` (`16KB` ELF) + `targetSdk 36` + Kotlin Plugin `.aar` + إعداد حزم `PAD` (`<=160 MB` Base / `<=1.4 GB` Total) + CI `arm64` |
| 05 | `P0` | [prompts/M05_lockstep_relay_verifier.md](prompts/M05_lockstep_relay_verifier.md) | `IMatchTransport` الثلاثي + `relay_server_go` (`10 Hz`, `HashCheckpoint` reconnect, Fail-Closed) + `verifier_cpp` Subprocess Pool + `docker-compose.yml` |
| 06 | `P1` | [prompts/M06_adaptive_ai_official_maps.md](prompts/M06_adaptive_ai_official_maps.md) | `AiCommander4Layer` (`5×5`) + `OfficialMapBuilder` (`4` خرائط بـ `BFS <=2t / <=5%`) |
| 07 | `P1` | [prompts/M07_full_87_roster_balance_gate.md](prompts/M07_full_87_roster_balance_gate.md) | حزم الـ `87/87` وحدة و `45` مبنى + اختبارات السمات الفريدة + بوابة التوازن `AI-vs-AI` بمستويين (`[40%,60%]` و `[38%,62%]`) |
| 08 | `P1` | [prompts/M08_scenario_runner_7_missions.md](prompts/M08_scenario_runner_7_missions.md) | `ScenarioRunner` الحتمي + `7` مهمات كاملة (`Tutorial` + `3` حملة + `3` تحديات) + اختبار Save/Reload |
| 09 | `P1` | [prompts/M09_vfx_audio_blender_pipeline.md](prompts/M09_vfx_audio_blender_pipeline.md) | VFX + الأسلحة الخارقة + `Protected <=24ch` Audio (`Opus 48 kHz`) + ترجمة `AR+EN` + `2D Codex` + `tools/blender_glb_pipeline/` |
| 10 | `P1/P2` | [prompts/M10_liveops_editor_replays_release.md](prompts/M10_liveops_editor_replays_release.md) | `Supabase` RLS/Migrations (على `postgres:16-alpine`) + الامتثال وحذف الحساب + محرر الخرائط + Replays + التدقيق النهائي |

---

## تشغيل عميل Godot 4.4.1 والاختبارات (`M03+`)

> **ملاحظة مهمة بعد أي `git clone` جديد:**
> لأن مجلد `godot_client/.godot/` مستبعد في `.gitignore`، يُعدّ تشغيل `--import` **خطوة مطلوبة مرة واحدة** بعد أي استنساخ (`clone`) جديد وقبل تشغيل `--quit` أو اختبارات Godot الآلية (لتوليد `.godot/extension_list.cfg` و `global_script_class_cache.cfg` واستيراد أصول `.glb` وتسجيل `IronHorizonSimBridge`):
>
> ```bash
> # 1. بناء مكتبة GDExtension (sim_bridge_gdext)
> cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DIRON_HORIZON_BUILD_GDEXT=ON
> cmake --build build -j$(nproc)
>
> # 2. خطوة مطلوبة مرة واحدة بعد أي clone جديد قبل --quit أو الاختبارات:
> godot --headless --path godot_client --import
>
> # 3. التحقق من تحميل المشروع والـ GDExtension وتشغيل اختبارات الدخان:
> godot --headless --path godot_client --quit
> godot --headless --path godot_client -s tests/run_smoke_test.gd
> ```

---

## كيف تبدأ فوراً؟
1. افتح مجلد `RTSGame` كمساحة عمل (Workspace) في أداة البرمجة بالذكاء الاصطناعي.
2. مرّر محتوى **[prompts/M01_core_math_terrain_nav.md](prompts/M01_core_math_terrain_nav.md)** في جلسة جديدة (مع التأكد من قراءة `docs/SPEC.md`).
3. بعد نجاح `ctest` و `clang-tidy`، افتح جلسة نظيفة لـ `M02` وهكذا حتى `M10`.
