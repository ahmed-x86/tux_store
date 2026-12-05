> ترجمة عربية لملف [DOCS/CONTRIBUTING.md](../DOCS/CONTRIBUTING.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# المساهمة في Tux Store

الهدف هو واجهة رسومية صغيرة وسريعة لإدارة حزم Arch Linux، تكون صادقة بشأن ما سيفعله pacman فعليًا. اقرأ [ARCHITECTURE.md](ARCHITECTURE.md) أولًا.

## البناء للتطوير

```bash
cargo build                 # debug build: executable + every libtux_*.so
./target/debug/tux-store
TUX_LOG=debug ./target/debug/tux-store
cargo test --workspace      # parsers, progress model, catalog helpers — no UI needed
```

`cargo run` وحده **لا يكفي**: فهو يبني البرنامج المضيف فقط، لا مكتبات الوحدات. استخدم `cargo build` (كل الأعضاء) أولًا، أو `make run`.

الإصدار: `cargo build --release`، أو `make`. والتثبيت: `sudo make install`.

## نمط الكود

- Rust 2021، وإعدادات `rustfmt` الافتراضية، ولا `unwrap()` على بيانات خارجية (مخرجات العمليات، الملفات، JSON).
- **لا تحجب أبدًا داخل `on_message`.** أنشئ خيطًا (thread) وانشر الإجابة لاحقًا.
- **كل عملية خارجية لها مهلة زمنية** — استخدم `tux_pacman::runner::run`، ولا تستخدم `Command::output()` مباشرةً.
- **أسماء الحزم غير موثوقة** حتى ينجح `is_valid_package_name`، وتُمرَّر إلى الأوامر بعد `--`.
- شارك المنطق كدوال عادية في `tux-pacman` (قابلة للاختبار)، واجعل الوحدات مجرد محوّلات رقيقة (thin adapters).
- **تبقى ملفات Slint خالية من المنطق:** تستقبل سلاسل ونسبًا مُنسَّقة؛ ويُجرى الحساب والتنسيق في `convert.rs`.
- سجّل باستخدام ماكروات `log` ([LOGGING.md](LOGGING.md)).

## أين تضيف الأشياء

| تريد أن… | ابدأ من هنا |
|---|---|
| استعلام pacman جديدًا للقراءة فقط | دالة في `tux-pacman/src/queries.rs` (+ اختبار وحدة)، ثم زوج طلب/إجابة في `Message` ومعالِج في `tux-search` |
| نوعًا جديدًا من المعاملات | متغيّر `Operation`، و`pacman_args()` في `tux-install`، وجدول المحطات في `progress.rs` |
| مطابقة أيقونة أفضل لتطبيق واحد | `alias_for()` / `fallback_hints()` في `tux-thumbnail/src/names.rs` |
| حقلًا جديدًا في صفحة التفاصيل | `PackageDetails` → `convert::details` → `UiPackageDetails` في `types.slint` → `details_view.slint` |
| لقطات شاشة لحزمة | مجلد في `data/pacman/screenshots/` ([SCREENSHOTS.md](SCREENSHOTS.md)) |
| حزمة إضافة تفاعلية (دليل تثبيت / إزالة) | ملف JSON في `data/scripts/` ([SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md)) |
| حزمة إضافة في صفحة تصنيفات | `"category"` / `"categories"` في ملف `data/scripts/*.json` الخاص بها ([TAXONOMY.md](TAXONOMY.md)) |
| فئة إضافة مخصّصة جديدة | مجلد في `data/pacman/addon_categories/` ([TAXONOMY.md](TAXONOMY.md#custom-add-on-categories)) |
| حزمة تخفيها عن المتجر | `data/pacman/hidden_packages.json` أو `~/.config/tux-store/hidden_packages.json` ([HIDDEN_PACKAGES.md](HIDDEN_PACKAGES.md)) |
| فئة أو تطبيقًا في الصفحة الرئيسية | `data/pacman/categories.json` |
| المجموعات التي تُطوى في عائلة واحدة | `data/pacman/group-families.json` ([TAXONOMY.md](TAXONOMY.md)) |
| مجموعة إضافات / حزم لغات مرتبطة بحزمة أم | ملف JSON في `data/pacman/special_case_packages/` ([ADDONS_SYSTEM.md](ADDONS_SYSTEM.md)) |
| تغييرًا في الثيم | `ui/theme.slint` |
| قدرة جديدة تمامًا | crate وحدة جديدة (انظر [ARCHITECTURE.md](ARCHITECTURE.md#adding-a-module)) |

## مساهمات جيدة للبداية

- استبدل الألوان السداسية الحرفية الثلاثة في أشرطة التقدّم بـ `Theme.*`.
- `prettify_name`: عالَج الاختصارات بشكل خاص (`vlc → VLC`, `gimp → GIMP`).
- دعم إلغاء المعاملات الجارية.
- حدّ لحجم ذاكرة التخزين المؤقت للأيقونات / إخلاء لها (تنتهي حاليًا صلاحية الذاكرة السلبية فقط).
- فك ترميز الصور بشكل غير متزامن لشريط الأغلفة (فك الترميز خارج خيط الواجهة).
- المزيد من اختبارات الوحدة: `ThemeDirs`، و`Catalog::load` مع مجلد مؤقت، وحدود `ConsoleBuffer`.

## إرسال تغيير

1. تغيير منطقي واحد لكل PR.
2. هل غيّرت متغيّر `Message` أو بنية مشتركة؟ حدّث كل وحدة تتعامل معه و`MESSAGE_BUS.md`؛ وأضف `#[serde(default)]` للحقول الجديدة.
3. هل غيّرت ABI الخاص بـ `.so`؟ ارفع `ABI_VERSION` في `tux-abi/src/module.rs`.
4. اشرح في نص الـ PR أي تغيير في المهل الزمنية أو حدود التزامن أو قواعد التحليل؛ فقد ضُبطت مقابل مخرجات pacman الحقيقية.
5. اختبر على نظام Arch حقيقي كلما أمكن: فصحة كثير من الأشياء تعتمد على مخرجات pacman الدقيقة.
6. شغّل `cargo fmt` و`cargo clippy --workspace` و`cargo test --workspace`.

## الإبلاغ عن المشكلات

أرفق `pacman -V`، وما إذا كنت تشغّل كجذر أم عبر `pkexec`، ومخرج `TUX_LOG=debug tux-store`، وللمشكلات المتعلقة بالتثبيت نصّ طبقة *Console*.
