> ترجمة عربية لملف [DOCS/PACKAGE_MODEL.md](../DOCS/PACKAGE_MODEL.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# نموذج الحزمة / البيانات

الملفات: `crates/tux-abi/src/message.rs`، `crates/tux-abi/src/text.rs`، `crates/tux-abi/src/package_manager.rs`، `crates/tux-abi/src/paths.rs`

بيانات خالصة ودوال مساعدة خالصة — بلا إدخال/إخراج، وتُشارك بين كل الوحدات.

النوعان `PackageManager` / `PackageManagers` موجودان في
`crates/tux-abi/src/package_manager.rs` وهما **مشتركان بين كل ملفات البيانات**،
لا السكربتات وحدها: القيم `pacman` و `apt` و `dnf` و `any`؛ والحقل إما قيمة
واحدة أو قائمة من 1..=3 مديرين (`any` لا يُدمج مع غيره)، وغياب الحقل يعني
`pacman`. وكل أشجار الخلفيات تعيش تحت مجلد `data/` واحد
(`data/pacman/`، `data/apt/`، `data/dnf/`، مع `data/scripts/` المشتركة)؛
والدالة `crates/tux-abi/src/paths.rs::for_backend` تُحوّل مسار الخلفية الافتراضية
إلى شجرة الخلفية المطلوب. راجع [APT_SYSTEM.md](APT_SYSTEM.md).

## البُنى

### `Package`
```rust
pub struct Package {
    pub name: String,         // pacman name, e.g. "libreoffice-fresh"
    pub repo: String,         // "extra", "core", … or "aur" when pacman does not know it
    pub version: String,      // إصدار المستودع، أو المحلي للحزم الغريبة
    pub description: String,
    pub installed: bool,
    pub installed_version: String, // الإصدار المحلي؛ فارغ إذا لم تكن مثبّتة
    pub update_available: bool,    // حكم الخلفية: الإصدار أحدث تمامًا
}
```
يُستخدم `repo = "aur"` أيضاً للحزم المثبّتة الغائبة عن قواعد بيانات المزامنة، وكنموذج بديل للإدخالات المختارة التي لا يجدها pacman.

الحقلان `installed_version` و`update_available` **ملك الخلفية**، ولا تحسبهما الواجهة أبداً.
يملؤهما كل محرك أثناء بناء الصف، بمقارنة الإصدار المرشّح `version` مع المحلي بقواعد
مدير الحزم نفسه: pacman/libalpm يستخدمان `vercmp`، وAPT مقارنة إصدارات Debian، وDNF
يستخدم `rpmvercmp`. ولا يرفع العلم إلا مرشّح **أحدث تماماً**؛ الإصدار المساوي أو الأقدم،
وغياب النسخة المحلية، والمرشّحات البديلة (`unknown` أو الفارغ) لا ترفعه أبداً.
و`Package::set_installed_version` هي الدالة المشتركة التي تسجّل الحقلين وتفرض هذه
الضوابط. تنسخ الواجهة العلم إلى `UiPackage` وترسم زر **Update** في صفحة الحزمة منه؛
ولا تقرأ `UpdatesReady` ولا تقارن الإصدارات بنفسها. الحقلان يستخدمان `#[serde(default)]`،
فالوحدات الأقدم والرسائل المخبأة تُقرأ بلا كسر (العلم `false`).

### `Dependency`
`{ name, size_bytes, installed }` — صف واحد من قائمة التبعيات.

### `PackageDetails`
خطة المعاملة كما يُبلغ عنها حلّال التبعيات الخاص بـ pacman.

| الحقل | المعنى |
|---|---|
| `app_size` | حجم الحزمة نفسها بعد التثبيت |
| `installed_deps` | التبعيات المخطّطة الموجودة بالفعل على القرص |
| `new_deps` | التبعيات المخطّطة التي لا تزال بحاجة للتثبيت |
| `total_download` | حجم تنزيل كل ما لم يُثبّت بعد |
| `total_installed` | حجم الخطة كاملة بعد التثبيت |
| `net_upgrade` | حجم ما **لم** يكن مثبّتاً بالفعل بعد التثبيت (0 عند إعادة التثبيت فقط) |
| `dependencies` | المثبّتة أولاً، ثم الجديدة |
| `plan_ok` | `false` عندما لا يُنتج pacman خطة (حزمة AUR / غريبة) |
| `is_meta` | `true` للحزمة الوصفية (`base-devel`، `base`، `*-meta`): حجم تثبيت 0 و `Depends On` مباشر غير فارغ. كلا المحركين يستخدم نفس القاعدة |
| `members` | مدخلات `Depends On` المباشرة محوّلة إلى حزم حقيقية (المستوى الأول فقط): الاسم، المستودع، الإصدار، الوصف، حالة التثبيت، الحجم بعد التثبيت/التنزيل، و `will_install`. فارغ للحزم العادية |

`total_footprint()` = `app_size + installed_deps + new_deps`؛ وتشتق الواجهة منه نسب الأشرطة الثلاثة.

### `MetaMember`

`{ name, repo, version, description, installed, installed_size, download_size, will_install }` — عضو مباشر واحد في حزمة وصفية. `will_install` يعني أن العضو ناقص وهو جزء من الخطة المحلولة. الحقلان `PackageDetails::is_meta` و `members` يستخدمان `#[serde(default)]`، فالرسائل والكاشات القديمة تُقرأ بدون كسر.

### بُنى أخرى
`Addon { label, package }`, `SpecialCase { kind, items, addon_for }`, `Section { id, title, packages }`, `Cover { name, images }`, `UpdateEntry { name, old_version, new_version }`.

يصف `DowngradeEntry { name, repo, local_version, repo_version }` حزمة مثبّتة إصدارها المحلي أحدث من إصدار مستودع المزامنة. يُنتَج بواسطة `tux_libalpm::downgrades()` وتحوّله الواجهة إلى صف `UiDowngrade`؛ راجع [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).

### `RemoveMode` و `Operation`
```rust
enum RemoveMode { Basic, Reset, Clean, Force, Complete }   // -R -Rn -Rs -Rdd -Rns
enum Operation {
    Install { name },
    Remove { name, mode },
    SystemUpgrade,                 // -Syu
    SystemDowngrade,               // -Syuu
    Downgrade { packages },        // -S <selected packages> only
}
```
يحلّ `RemoveMode` المكتوب محل سلسلة رايات خام، فلا تُمرّر الخلفية أبداً وسائط عشوائية إلى أمر ذي امتيازات.

تكون `Operation::is_system_change()` `true` للحالات `SystemUpgrade` و`SystemDowngrade` و`Downgrade { .. }`؛ وهي الاختبار المشترك لـ "هذا جاء من تدفق التحديثات".

## الدوال المساعدة (`text.rs`)

- `format_size(bytes)` → `"512 B"`, `"3.42 KiB"`, `"128.00 MiB"`, `"1.20 GiB"`.
- `prettify_name("telegram-desktop")` → `"Telegram Desktop"` (تحويل بسيط للحرف الأول لكل مقطع؛ دون جدول للاختصارات).
- `is_valid_package_name(name)` — قائمة سماح: غير فارغ، ≤ 128 بايت، حروف وأرقام ASCII و`@ . _ + -`، ويجب ألا يبدأ بـ `-` أو `.`. يُستخدم قبل وصول الاسم إلى سطر أوامر أو اسم ملف ذاكرة مؤقتة.
- `strip_ansi(text)` — يزيل متتاليات `ESC [ … final-byte`.
- `normalize_arabic(text)` — يوحّد أشكال الحروف العربية المستخدمة في البحث: `ا/أ/إ/آ/ٱ → ا`, `ي/ى → ي`, `ة/ه → ه`؛ وكل ما عداها يبقى كما هو. راجع [ARABIC_SEARCH.md](ARABIC_SEARCH.md).
- `contains_arabic(text)` — يحدّد ما إذا كان النص يحتوي على حروف عربية، ويُستخدم لتفعيل مطابقة الوصف عند الاستعلامات العربية.

تُنظَّف اللواحق بنمط AUR (`-git`, `-bin`, …) في `tux-thumbnail/src/names.rs`، لأن تخمين الأيقونة هو الوحيد الذي يحتاج إليها.
