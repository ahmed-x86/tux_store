> ترجمة عربية لملف [DOCS/ADDONS_SYSTEM.md](../DOCS/ADDONS_SYSTEM.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# الإضافات وحزم اللغات

الملفات: `data/pacman/special_case_packages/*.json`, `crates/tux-search/src/catalog.rs`

تتناول هذه الصفحة الإضافات التي تنتمي إلى **حزمة أم** (حزم لغات LibreOffice، وإضافات VLC، وبيانات Tesseract…). تظهر هذه في صفحة الحزمة الأم وفي عرض "الإضافات"، لا كمداخل تصنيف مستقلة. أما **حزم الإضافات التفاعلية** (سكربت بصفحته الخاصة وزر تثبيت و`category` اختياري) فموثّقة في [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md).

بعض التطبيقات لديها منظومة من الإضافات أو حزم اللغات الرسمية (LibreOffice، aspell، …). وبدلًا من تثبيت هذه العلاقات بشكل ثابت، يقرأ Tux Store ملف JSON واحدًا لكل حزمة أم.

## صيغة الملف

```json
{
  "package": "libreoffice-fresh",
  "language_packs": { "Arabic": "libreoffice-fresh-ar", "French": "libreoffice-fresh-fr" }
}
```

يمكن تسمية الخريطة `language_packs` أو `addons`؛ ويصبح عنوان قسم الواجهة **Language Packs** أو **Addons** وفقًا لذلك. وعند وجودهما معًا يفوز `language_packs`. وإذا غاب `package` يُستخدم اسم الملف.

## التحميل (`Catalog::load`)

عند بدء الوحدة، يقرأ `tux-search` كل ملف `*.json` في المجلد (مرتبةً حسب اسم الملف) ويبني:

- `specials: parent → { kind, items }` (العناصر مرتبة حسب التسمية)
- `addon_of: addon package → parent` — البحث العكسي

الملفات غير الصالحة تُسجَّل كتحذيرات وتُتجاهل. وغياب البيانات لا يوقف التشغيل أبدًا.

## التدفق

1. `DetailsRequested{name}` → يجيب البحث بـ `DetailsReady{ …, special }`، حيث `special = Catalog::special_for(name)`.
2. **عرض حزمة أم:** تملأ `special.items` بطاقة الإضافة (تُعرض أول 6، و"View more" تفتح عرض المتجر).
3. **عرض إضافة:** يُنتج `special.addon_for` الشريط "This package is an addon for *parent*"، الذي يربط بالعودة إلى الحزمة الأم.
4. الضغط على أي رابط إضافة/أم يَنشر `ExactRequested{name}`؛ ويجيب البحث بـ `ExactReady{package}` وتفتح الواجهة تلك الصفحة — وهي تمامًا المسار الذي تستخدمه `tux-store openpackage <name>`.
5. "View more" تنتقل إلى عرض الإضافات وتَنشر `AddonsRequested{package}`؛ ويجيب البحث بـ `AddonsReady` باستخدام **`pacman -Si` واحد** للقائمة كلها (بحيث تحصل كل إضافة على مستودعها وإصدارها ووصفها الحقيقيين).

تُطلب أيقونات الإضافات كما أي أيقونة أخرى (أسماء مثل `libreoffice-fresh-ar` مجمّعة تحت `data/pacman/images/icons/libreoffice-fresh/`).
