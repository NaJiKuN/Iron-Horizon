# PixelForge MCP Setup (`IRON HORIZON: TACTICAL COMMAND` — `v4.2`)

هذا المجلد يحتوي على إعدادات وقوالب خادم **`pixelforge-mcp`** لتوليد سبرايتات البكسل وبلاطات التضاريس المتوافقة مع معمارية **`2.5D` True `2:1` Dimetric (`30.00°` Pitch, `45.00°` Azimuth, `16 px = 1.0m`)** عبر Google Gemini قبل تمريرها إلى خط الخبز في `tools/pixel_bake_pipeline/bake_from_sprite_stack.py` (`M09a`).

---

## 1. التثبيت والتشغيل / Installation

تم تثبيت الحزمة **`pixelforge-mcp@0.3.0`** وإعداد ملف **[`.mcp.json`](../../.mcp.json)** في جذر المشروع:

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
ضع مفتاحك الحقيقي في متغير البيئة `GEMINI_API_KEY` (راجع [`.env.example`](../../.env.example) ولا تضع أي مفاتيح سرية داخل Git):

```bash
export GEMINI_API_KEY="your-gemini-api-key"
```

للتحقق السريع من التثبيت:
```bash
which pixelforge-mcp
```

---

## 2. الأدوات المتوفرة في `pixelforge-mcp`

- **`forge_sprite`**: توليد سبرايت واحد للوحدات أو المباني مع قص تلقائي وإزالة خلفية (`background: "chromakey"` موصى به للحفاظ على حدود `#12161E`).
- **`forge_animation`**: توليد إطارات حركة متناسقة عبر سلسلة مراجع (`useReferenceChain: true`) لمشاة `24×24` (`4` لقطات × `4` إطارات).
- **`forge_tileset`**: توليد بلاطات تضاريس متصلة بلا فواصل (`Seamless`) للبيئات الأربع الرسمية (`64×64`).
- **`forge_item_kit`**: توليد حتى `16` أيقونة أو قطعة مرتبطة دفعة واحدة (مثل الصناديق والألغام وأيقونات الـ HUD).
- **`process_sprite` / `optimize_sprite`**: تنظيف السبرايتات وتقليصها بدقة البكسل النقية (`Area-Averaging` دون تنعيم ضبابي).

---

## 3. قوالب المقاسات والألوان (`sprite_presets.json`)

يحدد الملف [`sprite_presets.json`](sprite_presets.json) القياسات المعتمدة من `docs/SPEC.md` (`v4.2`):

| الفئة | المقاس القياسي (`px`) | المجلد المستهدف |
| :--- | :---: | :--- |
| المشاة (`8` اتجاهات × `4` حركات × `4` إطارات) | `24×24` | `assets_raw/sprites/units/infantry/` |
| المسيّرات / الألغام / الصناديق | `32×32` | `assets_raw/sprites/units/micro/` |
| المركبات الخفيفة / الأبراج `1×1` | `48×48` | `assets_raw/sprites/units/light/` |
| الدبابات / المدفعية / الحاصدات / الطائرات / السفن المرافقة | `64×64` | `assets_raw/sprites/units/heavy/` |
| العملاقة `T3` / السفن القيادية / النماذج الحصرية | `80×80` | `assets_raw/sprites/units/colossus/` |
| المباني غير المقصوصة (`1×1`, `2×2`, `3×3`, `4×4`) | `64×64` .. `208×192` | `assets_raw/sprites/structures/` |
| بلاطات التضاريس (`4` بيئات رسمية) | `64×64` | `assets_raw/sprites/terrain/` |

> **ملاحظة هندسية (`AGENTS.md` §2)**: تبقى جميع ملفات إعداد `pixelforge` والألوان السداسية خارج `data/`، بينما يقرأ `tools/pixel_bake_pipeline/bake_from_sprite_stack.py` السبرايتات من `assets_raw/sprites/` لتجميع الأطالس الـ `10` وجداول `FORMAT_RGBA8 FrameRect LUT`.
