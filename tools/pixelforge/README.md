# PixelForge MCP Setup (`IRON HORIZON: TACTICAL COMMAND` — `v4.2`)

هذا المجلد يحتوي على إعدادات وقوالب خادم **`pixelforge-mcp@0.3.0`** بوصفه **المسار الرديف (`Auxiliary Path`)** لتوليد الأيقونات ثنائية الأبعاد (`HUD`/`Codex`) وبلاطات التضاريس المتصلة (`64×64` عبر `forge_tileset`، إضافةً إلى السبرايتات الاختيارية ثنائية الأبعاد) المتوافقة مع معمارية **`2.5D` True `2:1` Dimetric (`30.00°` Pitch, `45.00°` Azimuth, معيّن بلاطة `48×24 px`, مقياس إسقاط `16/√2 px/m`, درجة ارتفاع `24 px`)** عبر Google Gemini، إلى جانب **خط إنتاج MagicaVoxel (`.vox`، `ephtracy/voxel-model` MIT) الأساسي الأول** في `cargo xtask pixel-bake` (`crates/xtask`، `M09a`).

---

## 1. التثبيت والتشغيل / Installation

يُشغَّل الخادم **`pixelforge-mcp@0.3.0`** مباشرةً عبر **`npx`** (لا يتطلب تثبيتاً عاماً في `PATH`) عبر ملف **[`.mcp.json`](../../.mcp.json)** في جذر المشروع:

```json
{
  "mcpServers": {
    "pixelforge": {
      "command": "npx",
      "args": ["-y", "pixelforge-mcp@0.3.0"],
      "env": {
        "GEMINI_API_KEY": "${GEMINI_API_KEY}"
      }
    }
  }
}
```

### ضبط مفتاح Gemini API
ضع مفتاحك الحقيقي في متغير البيئة `GEMINI_API_KEY` (راجع [`.env.example`](../../.env.example) ولا تضع أي مفاتيح سرية داخل Git — ملف `.env` محمي في `.gitignore`):

```bash
export GEMINI_API_KEY="your-gemini-api-key"
```

للتحقق السريع من تشغيل الخادم عبر `npx` (يُغلق الخادم بنظافة فور إغلاق `stdin`):
```bash
timeout 5 npx -y pixelforge-mcp@0.3.0 </dev/null
```
*(في حال ظهر خطأ كاش `ENOENT` داخل `~/.npm/_npx` من تثبيت سابق، نظّف الكاش بـ `rm -rf ~/.npm/_npx` ثم أعد تشغيل الأمر.)*

---

## 2. الأدوات والقيود الهندسية في `pixelforge-mcp@0.3.0`

- **`forge_sprite`**: توليد سبرايت واحد مع قص وإزالة خلفية تلقائياً.
- **`forge_animation`**: مسار اختياري رديف لتوليد إطارات حركة متناسقة عبر سلسلة مراجع (`useReferenceChain: true`) لمشاة `24×24` (`4` حركات × `4` إطارات، بهامش شفاف `>= 1px`؛ مع العلم أن المشاة والأبطال الأساسيين في `M09a` يُولَّدون إجرائياً من `5` فتحات فوكسل معيارية وهيكل مفاصل موحّد من `6` أجزاء لـ `128` إطاراً داخل `crates/xtask/src/vox_pipeline/procedural_vox_gen.rs`).
- **`forge_tileset`**: توليد بلاطات تضاريس متصلة بلا فواصل (`Seamless`) للبيئات الأربع الرسمية (`64×64`).
- **`forge_item_kit`**: توليد حتى `16` أيقونة أو قطعة مرتبطة دفعة واحدة (مثل الصناديق والألغام وأيقونات الـ HUD).
- **`process_sprite` / `optimize_sprite`**: تنظيف وتقليص السبرايتات.

### قيود إلزامية معالَجة في `sprite_presets.json` و`cargo xtask pixel-bake`
1. **قيد المقاسات القياسية `STANDARD_SIZES = [16, 24, 32, 48, 64, 96, 128]`**:
   - يقرّب `pixelforge-mcp` أي قيمة `size > 0` إلى أقرب قيمة في `STANDARD_SIZES` (لذلك لا يُنتج مباشرةً `80×80` أو `112×112` أو `160×144` أو `208×192`).
   - **الحل المعتمد**: مرّر **`size: 0`** (`pixelforge_size_param: 0`) لكل مقاس خارج `STANDARD_SIZES` لتخطي التقريب، ثم يتولى `cargo xtask pixel-bake` التصغير الدقيق (`Nearest-Neighbor` / `Box-Quantize`) والتوسيط على الإطار المستهدف.
2. **تعارض `square: true` مع المباني المستطيلة**:
   - مباني `3×3` (`160×144`) و`4×4` (`208×192`) و`4×2` (`208×192`, `neutral_hydro_dam`) غير مربعة — يجب تمرير **`square: false`** لها (مضبوط صراحةً في `sprite_presets.json`).
3. **حواف `chromakey` وتآكل اللون الزيتوني (`HFS`)**:
   - خلفية `chromakey` (`#00FF00`) في `pixelforge-mcp@0.3.0` تطبق تنعيم ألفا خماسي النقاط (`5-tap`) (وتحقن `forge_animation` طلب حد خارجي بسمك `2-3 px`)، ما قد يترك هالة شبه شفافة أو يأكل دروع `HFS` الزيتونية (`#2F3526`, `#556144`).
   - **الحل المعتمد**: استخدام **`background: "white"`** (`#FFFFFF`) لسبرايتات `HFS` (يتجاوز الإعداد الافتراضي `"chromakey"` في قوالب الوحدات/المباني؛ يُبقي جميع ألوان `HFS` — شاملاً الحد الداكن `#12161E` عند `alpha=0.929` والرملي `#C2B280` عند `alpha=0.498` — فوق `solidThreshold=0.35` دون تآكل، بعكس `"night"` `#0A0A2E` الذي يؤاكل الحد الداكن `#12161E` عند `alpha=0.348 < 0.35`!)، وتشغيل خط التنظيف في `cargo xtask pixel-bake` (`alpha_hard_threshold: 192`, `green_despill: true`, وتوحيد الحد الخارجي إلى **`1px #12161E`** بألفا ثنائية صافية).
4. **منع تصادم قناع لون الفريق (`Mask.R`) مع إضاءة `ATC` السماوية (`#38BDF8`)**:
   - يُخصَّص **الأرجواني النقي `#FF00FF` حصراً** لمناطق لون الفريق (`Mask.R`)؛ **يُحظر استخدام السماوي (`cyan`)** كمفتاح للون الفريق كي لا يتصادم مع انبعاثات ليزر `ATC` (`#38BDF8 -> Mask.G`).

---

## 3. قوالب المقاسات والألوان (`sprite_presets.json`)

يحدد الملف [`sprite_presets.json`](sprite_presets.json) القياسات المعتمدة من `docs/SPEC.md` (`v4.2`):

| الفئة | المقاس القياسي (`px`) | `size` في `pixelforge` | `square` | المجلد المستهدف |
| :--- | :---: | :---: | :---: | :--- |
| المشاة (`8` اتجاهات × `4` حركات × `4` إطارات) | `24×24` | `24` | `true` | `assets_raw/sprites/units/infantry/` |
| المسيّرات / الألغام / الصناديق | `32×32` | `32` | `true` | `assets_raw/sprites/units/micro/` |
| المركبات الخفيفة / البرمائيات / الأبراج `1×1` | `48×48` | `48` | `true` | `assets_raw/sprites/units/light/` |
| الدبابات / المدفعية / الحاصدات / الطائرات / السفن المرافقة | `64×64` | `64` | `true` | `assets_raw/sprites/units/heavy/` |
| العملاقة `T3` / السفن القيادية / النماذج الحصرية / `Dropship` | `80×80` | `0` *(تحجيم في `bake`)* | `true` | `assets_raw/sprites/units/colossus/` |
| المباني `1×1` (`1`-dir غير مقصوصة) | `64×64` | `64` | `true` | `assets_raw/sprites/structures/1x1/` |
| المباني `2×2` (`1`-dir غير مقصوصة) | `112×112` | `0` *(تحجيم في `bake`)* | `true` | `assets_raw/sprites/structures/2x2/` |
| المباني `3×3` (`1`-dir غير مقصوصة) | `160×144` | `0` *(تحجيم في `bake`)* | `false` | `assets_raw/sprites/structures/3x3/` |
| المباني `4×4` (`1`-dir غير مقصوصة) | `208×192` | `0` *(تحجيم في `bake`)* | `false` | `assets_raw/sprites/structures/4x4/` |
| السد المائي `4×2` (`neutral_hydro_dam`) | `208×192` | `0` *(تحجيم في `bake`)* | `false` | `assets_raw/sprites/structures/4x2/` |
| بلاطات التضاريس (`4` بيئات رسمية) | `64×64` | `64` | `—` *(دائماً `1:1` في `forge_tileset`)* | `assets_raw/sprites/terrain/` |

> **ملاحظة هندسية (`AGENTS.md` §2 & §4)**: تبقى جميع ملفات إعداد `pixelforge` والألوان السداسية خارج `data/`. يعمل `pixelforge-mcp` (`assets_raw/sprites/`) كمسار رديف للأيقونات ثنائية الأبعاد وبلاطات التضاريس (`64×64`) والسبرايتات الاختيارية، بينما يعتمد `cargo xtask pixel-bake` (`crates/xtask` بـ `#![forbid(unsafe_code)]`) على نماذج **MagicaVoxel (`.vox`)** القياسية (`assets_raw/voxels/` أو المولّدة برمجياً بهوية أصلية 100% بمقياس `1 Voxel = 10 cm`) كمصدر أساسي أول لتصيير الأطالس الـ `10` (`mipmaps/generate=false`) وجداول `2048×2 FORMAT_RGBA8 FrameRect LUT`.
