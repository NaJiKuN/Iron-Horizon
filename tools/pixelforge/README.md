# PixelForge MCP — دليل توليد سبرايتات IRON HORIZON (`2.5D` Isometric Pixel Art)

تم ربط خادم **`pixelforge-mcp`** ([`freema/pixelforge-mcp`](https://github.com/freema/pixelforge-mcp)) بالمشروع لتوليد سبرايتات البكسل، سلاسل الحركة، وبلاطات التضاريس مباشرة عبر أي عميل MCP متوافق (مثل Claude Code / Cursor / Claude Desktop) باستخدام Google Gemini، مع الحفاظ التام على مواصفات **`IRON HORIZON v4.1`** (`16 px = 1.0m` و`Nearest-Neighbor` بدون mixels).

---

## 1. الإعداد والتشغيل السريع

### المتطلبات
- **Node.js `>= 20`** (`node` و`npx`)
- مفتاح **`GEMINI_API_KEY`**

### خطوات التفعيل
1. انسخ ملف البيئة النموذجي وضع مفتاح Gemini الخاص بك داخل `.env` (الملف مستبعد تلقائياً في `.gitignore` ولن يُرفع إلى Git):
   ```bash
   cp .env.example .env
   # ثم أضف قيمة GEMINI_API_KEY داخل .env
   ```
   أو صدّر المفتاح مباشرة في الطرفية:
   ```bash
   export GEMINI_API_KEY="your-gemini-api-key"
   ```

2. تم تجهيز ملف **[`/.mcp.json`](../../.mcp.json)** في جذر المشروع تلقائياً لتتعرف عليه أدوات MCP مباشرة.
   وللإضافة اليدوية عبر **Claude Code CLI**:
   ```bash
   claude mcp add pixelforge npx -y pixelforge-mcp@latest --env GEMINI_API_KEY="$GEMINI_API_KEY"
   ```
   أو تشغيل الخادم عبر سكربت التحقق المساعد:
   ```bash
   ./scripts/run_pixelforge_mcp.sh
   ```

---

## 2. الأدوات المتوفرة داخل `pixelforge-mcp`

| الأداة | الاستخدام في IRON HORIZON |
| :--- | :--- |
| `forge_sprite` | توليد سبرايت مفرد (هيكل دبابة، برج، مبنى، أيقونة وحدة) مع إزالة خلفية Chroma Key (`"chromakey"`). |
| `forge_animation` | توليد إطارات حركة متسلسلة عبر Reference Chain (حركات المشاة `Idle / Sprint / Fire / KneelProne` أو مؤثرات VFX). |
| `forge_tileset` | توليد بلاطات تضاريس قابلة للتكرار (`seamless`) بدون إزالة خلفية (`32×32` أو `64×64`). |
| `forge_item_kit` | توليد دفعة حتى `16` سبرايت متناسقة في شبكة واحدة وتقسيمها تلقائياً (مفيد لأيقونات الـ HUD والـ Codex والـ VFX). |
| `process_sprite` / `optimize_sprite` | قص تلقائي، إزالة الخلفية الخضراء في فضاء HSV، وتصغير الصور إلى دقة البكسل الحقيقية. |

---

## 3. المقاسات القياسية المعتمدة للمشروع (`sprite_presets.json`)

راجع **[`tools/pixelforge/sprite_presets.json`](sprite_presets.json)** للقيم الكاملة المتوافقة مع `docs/SPEC.md` (`v4.1`):

- **المشاة (`Infantry`)**: `24×24 px` — `8` اتجاهات، `4` مقاطع (`Idle`, `Sprint`, `Fire`, `KneelProne`)، خلفية `chromakey`.
- **المركبات (`Vehicle Hull / Turret`)**: `48×48` إلى `64×64 px` — فصل الهيكل (`16` اتجاه) عن البرج (`16` اتجاه، أو `32` لـ Tier-3 Colossi)، خلفية `chromakey`.
- **الوحدات العملاقة والبحرية (`Colossus / Naval`)**: `80×80 px`.
- **المباني (`Buildings`)**: `96×96` إلى `128×128 px` — اتجاه واحد (أو `4` اتجاهات مع دوران `90°`).
- **التضاريس (`Tilesets`)**: `32×32` أو `64×64 px` عبر `forge_tileset`.

### لوحات ألوان الفصائل
- **`ATC`**: رمادي أردوازي + أزرق فولاذي مع علامات Cerulean.
- **`VID`**: حديد داكن وفحمي مع شرائط Crimson حمراء.
- **`HFS`**: مغرة صحراوية وبرونز معتّق مع شرائط Amber برتقالية.

---

## 4. التكامل مع خط الإنتاج (`M09a`)

1. احفظ السبرايتات الخام المولّدة من `pixelforge-mcp` تحت مجلد **`assets_raw/sprites/`** (مثلاً `assets_raw/sprites/vehicles/atc_mbt_hull.png`).
2. في المعلم **`M09a`**، يعالج خط الخبز الآلي `tools/pixel_bake_pipeline/` هذه الأصول لتحويلها إلى أطالس **`Diffuse + Normal + TeamColorMask + Pivot JSON`** (بإحداثيات صحيحة `_px` خالية من الفاصلة العائمة) وتعبئتها داخل `pad_pixel_pack/` وربطها في `data/asset_manifest.json` دون أي تعديل على `core_sim/`.
