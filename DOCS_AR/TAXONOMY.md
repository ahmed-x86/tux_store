> ترجمة عربية لملف [DOCS/TAXONOMY.md](../DOCS/TAXONOMY.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# القائمة الجانبية: المستودعات والمجموعات والتصنيفات

الملفات: `crates/tux-pacman/src/{taxonomy,taxonomy_state}.rs`،
`crates/tux-dnf/src/taxonomy.rs`، `crates/tux-apt/src/taxonomy.rs`،
`crates/tux-appstream/`، `data/pacman/group-families.json`،
`data/pacman/addon_categories/`

للقائمة الجانبية ثلاثة أقسام للتصفح. تُكتشف المستودعات والمجموعات وتصنيفات
AppStream من الجهاز في وقت التشغيل عبر `PackageEngine::taxonomy_section(kind)`
و`PackageEngine::taxonomy_packages(kind, id)` (عبر `tux-prime-package-manager`)؛
والتكوين الوحيد المُرسَل مع التطبيق هو `<data_root>/group-families.json` إضافةً
إلى تصنيفات الإضافات المخصصة الاختيارية في `<data_root>/addon_categories/`.
لا شيء منها قائمة مكتوبة يدويًا بالحزم.

```
Side menu (via PackageEngine)
├── Categories     AppStream catalogs + system category tree + <data_root>/addon_categories/
├── Groups         Arch: pacman -Sgg ∪ -Qg · Fedora: dnf comps groups · APT: Section groups
└── Repositories   Arch: pacman.conf · Fedora: yum.repos.d · APT: sources.list*
```

تبني كل خلفية اكتشافها وتحفظه مؤقتًا على خيط عامل، وتُسقِطه عند انتهاء عملية
تثبيت أو إزالة أو سكربت إضافة أو تغيير المحرك عبر `invalidate_caches()`.

## المستودعات

صفّ المستودع هو قسم `[section]` واحد من `/etc/pacman.conf` بترتيب
**التسجيل** (الترتيب الذي يستخدمه pacman نفسه)، ولا يُرتَّب أبجديًا أبدًا:

| الجزء | المصدر |
|---|---|
| الاسم | `pacman-conf --repo-list` |
| عدد الحزم / عدد المثبّتة | `pacman -Sl` مدمجًا مع `/var/lib/pacman/local` |
| شارة `Official` / `Third-party` | مضيفو أسطر `Server` في المستودع مقارَنةً بـ `/etc/pacman.d/mirrorlist` |
| قائمة الحزم | كل حزمة مزامنة في ذلك المستودع، مثبّتة كانت أم لا |

يُستخدم أيضًا الحلّ الاحتياطي الموثّق: مستودع يشير `Include` فيه إلى
`/etc/pacman.d/mirrorlist` يُعدّ رسميًا حتى لو تعذّرت قراءة خوادمه الموسّعة.

يفتح المستودع يرسل `TaxonomyPackagesRequested { kind: Repository, id }`.
ويكون الجواب `TaxonomyPackagesReady` بالقائمة الكاملة، تُعرض الإدخالات
المثبّتة أولًا ثم بترتيب A-Z. وتُحذف الحزم المخفية (انظر
[HIDDEN_PACKAGES.md](HIDDEN_PACKAGES.md)).

**مستودعات الإضافات** تُضاف في بداية هذا القسم من
`tux-prime-package-manager` وليس من أي backend: معرّفاتها `addon-repo:<id>`،
وشارتها `Add-on repository`، وقائمة حزمها هي حزم الإضافات التي تسمّيها بـ `repo`.
انظر [ADDON_REPOS.md](ADDON_REPOS.md).

## المجموعات

المجموعات هي تلك المعلَنة في **قواعد بيانات المزامنة جميعها** (`pacman -Sgg`)
مضمومةً إلى المجموعات المعلَنة في **جميع الحزم المثبّتة** (`pacman -Qg`).
والمرور الثاني هو ما يجعل المجموعات المحلية أو الخاصة بـ AUR فقط مثل `cs50`
أو `selinux` مرئية. والمجموعة الموجودة في المرور المحلي فقط تحصل على شارة
`Local only`.

### دمج المجموعات المتقاربة في عائلات

تحتوي مستودعات Arch على مجموعات كثيرة متقاربة جدًا (`gnome`،
`gnome-extra`، `gnome-circle`، `kde-games`، `kde-pim`، …). وصفحة المجموعات
تدمجها **فقط عندما تشترك في كلمة أولى كاملة**:

- `gnome`, `gnome-extra`, `gnome-circle` ← عائلة **gnome** واحدة؛
- `kde-games`, `kde-pim` ← عائلة **kde** واحدة؛
- `kdevelop` تبقى وحدها: `kde` كلمة كاملة، وليست بادئة.

تُوجد الكلمة الأولى بالتقسيم عند غير الأبجدية الرقمية وعند حدّ الحرف/الرقم:
`xfce4-goodies` ← `xfce` + `4` + `goodies`. ولا تُنشأ عائلة إلا إذا كان لها
على الأقل `min_family_size` عضوًا، وكان مفتاحها بطول `min_key_len` أحرف على
الأقل، ولم يكن في `never`.

يضبط `data/pacman/group-families.json` الخوارزمية:

```json
{
  "min_family_size": 2,
  "min_key_len": 2,
  "never": ["lib", "python", "perl", "ruby", "go", "rust"],
  "aliases": { "kubectl": "kubernetes" },
  "force": {},
  "labels": { "kde": "KDE", "gnome": "GNOME" },
  "bundles": {}
}
```

| المفتاح | المعنى |
|---|---|
| `min_family_size` | عدد الأعضاء اللازم لتكوين عائلة |
| `min_key_len` | أصغر طول مسموح لمفتاح العائلة |
| `never` | كلمات أولى يجب ألا تُكوّن عائلة أبدًا |
| `aliases` | تعيين كلمة أولى إلى مفتاح عائلة آخر (`kubectl-*` ← `kubernetes`) |
| `force` | فرض اسم مجموعة معيّن في مفتاح عائلة |
| `labels` | التسمية المعروضة لمفتاح العائلة |
| `bundles` | عائلات مصنوعة يدويًا لا يشترك أعضاؤها في كلمة أولى |

نسخة في `~/.config/tux-store/group-families.json` مقدَّمة على الملف المُرسَل
مع التطبيق. والملف غير القابل للقراءة أو غير الصالح يُسجَّل ويُستخدم المرشَّح
التالي. **لا تُفقد أي مجموعة:** فكل مجموعة إما أن تصبح عضوًا في عائلة أو صفًّا
مفردًا.

صفّ العائلة يحمل `expandable: true`؛ والنقر عليه يعرض مجموعاته الأعضاء كصفوف
بعمق 1. وفتح صفّ مفرد يرسل `TaxonomyPackagesRequested` ويعيد اتحاد أعضائه،
تُعرض المثبّتة أولًا ثم بترتيب A-Z.

## التصنيفات

AppStream هو المصدر الوحيد لتصنيفات التطبيقات؛ فـ pacman لا يملك تصنيفات.
ويجمع الاكتشاف بين ثلاثة أشياء:

1. **المكوّنات** — اسم الحزمة واسم العرض والملخّص ومعرّفات freedesktop الخام
   للتصنيف من كتالوجات AppStream (`/usr/share/swcatalog/xml/*.xml.gz`
   والمواقع الأخرى التي يعرفها `tux-appstream`).
2. **شجرة التصنيفات** — الشجرة الافتراضية الخاصة بالنظام، تُقرأ من
   `libappstream` عبر `as_get_default_categories()`. وهي توفّر المعرّفات
   والعناوين المترجمة والأيقونات والتداخل والترتيب.
3. **فهرس الحزم** — `pacman -Sl` مع قاعدة البيانات المحلية، لحذف مدخلات
   الكتالوج القديمة ومعرفة الصفوف المثبّتة.

إذا تعذّر تحميل `libappstream`، يعود المتجر إلى تصنيف لكل معرّف خام بصيغة
مقروءة (مثلًا `AudioVideo` ← “Audio Video”). ولا يعود أبدًا إلى جدول مكتوب
يدويًا. ويُبلَّغ عن المصدر باسم `libappstream` أو `raw-ids`.

التصنيف الذي لم يتبقَّ فيه حزم بعد الدمج لا يُعرض. والمعرّفات الخام التي لا
يطالب بها أي عقدة في الشجرة تُجمع في التصنيف الأخير **Other** بدل أن تُحذف.

على جهاز Arch نموذجي، تكون معرّفات AppStream وعناوينها في المستوى الأعلى هي:

| المعرّف | العنوان |
|---|---|
| `audio-video` | Audio & Video |
| `developer-tools` | Developer Tools |
| `education` | Education |
| `games` | Games |
| `graphics` | Graphics & Photography |
| `office` | Office |
| `science` | Science |
| `communication` | Communication & News |
| `utilities` | Utilities |
| `other` | Other (تُنشأ فقط للمعرّفات الخام غير المطالب بها) |

الأبناء مثل `audio-video/music-players` و`developer-tools/ide` و
`games/strategy` صفوف منفصلة بعمق 1 ومعرّف أب.

### حزم الإضافات في التصنيفات

حزم الإضافات التفاعلية (`data/scripts/*.json`) ليست مكوّنات AppStream.
تُشارك في تصنيف واحد أو أكثر بالمفتاحين العلويين `category` (اسم واحد،
مُبقىً لملفات الإصدارات الأقدم) و`categories` (قائمة):

```json
{
  "id": "gaming-setup-id-1",
  "title": "Gaming setup",
  "categories": ["games", "artcraft"],
  "show_on_home": true
}
```

- كل اسم هو **معرّف** AppStream (`utilities`) أو **عنوانه** (`Utilities`)، أو
  معرّف/عنوان **تصنيف إضافة مخصص** (`artcraft`)؛ وتُهمَل حالة الأحرف
  والمسافات و`&` و`_` و`-`.
- كل سكربت يسمّي تصنيفًا واحدًا على الأقل يُضاف إلى **جميعها**، سواء كان
  `show_on_home` مضبوطًا أم لا. المفتاحان مستقلان، ويُدمج المفتاح المفرد
  `category` مع القائمة.
- تُدرج الإضافة مثل أي حزمة: يُستخدم عنوانها الحقيقي ووصفها وإصدارها وحالتها
  من حيث التثبيت، والنقر عليها يفتح صفحة الإضافة.
- الاسم الذي لا يطابق شيئًا يُسجَّل كتحذير ويُتجاهَل؛ أما الأسماء الأخرى
  فتعمل. يجب أن يكون تصنيف AppStream موجودًا على النظام، بينما يُرسَل
  التصنيف المخصص مع المتجر.
- المفتاحان `category` / `categories` خاصّان بـ JSON الخاص بالسكربت نفسه؛
  ولا حاجة إلى ملف منفصل أو قائمة مركزية. انظر
  [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md).

### تصنيفات الإضافات المخصصة

التصنيف المخصص هو مجلد تحت `data/pacman/addon_categories/` (مُرسَل مع التطبيق) أو
`~/.config/tux-store/addon_categories/` (خاص بالمستخدم؛ والأول الذي يحمل
المعرّف نفسه يفوز). اسم المجلد هو المعرّف، ويحتوي ملف JSON بالاسم نفسه
واختياريًا صورته:

```text
data/pacman/addon_categories/artcraft/
├── artcraft.json
└── artcraft.svg
```

```json
{
  "schema": 1,
  "id": "artcraft",
  "title": "ArtCraft",
  "description": "Apps and add-ons from the ArtCraft suite.",
  "icon": { "file": "artcraft.svg" }
}
```

| المفتاح | مطلوب | المعنى |
|---|---|---|
| `schema` | لا | `1` (الإصدار الوحيد) |
| `id` | نعم | اسم المجلد: أحرف صغيرة وأرقام و`- _ . +` فقط |
| `title` | نعم | اسم الصف في صفحة التصنيفات (من 1 إلى 80 حرفًا) |
| `description` | لا | جملة واحدة عن التصنيف |
| `icon` | لا | مصدر صورة الصف، انظر أدناه |

يحدّد `icon` **مصدرًا واحدًا فقط**:

| المفتاح | الصورة المصغّرة |
|---|---|
| `file` | ملف `.svg` / `.png` / `.ico` **بجوار ملف JSON** (اسم الملف فقط) |
| `url` | رابط `https://` عادي على مضيف موثوق، يُنزَّل مرة واحدة ويُخزَّن مؤقتًا |
| `flathub` | **معرّف تطبيق** Flathub فقط (`org.gnome.Builder`)؛ والمتجر يبني رابط الأيقونة بنفسه |

```json
"icon": { "flathub": "org.gnome.Builder" }
```

تتحول الأشكال الثلاثة إلى نوع طلب أيقونة نفسه الذي تستخدمه حزم الإضافات،
تحت المفتاح `addon-category-<id>`، فتخزّن وحدة الصور المصغّرة مؤقتًا مثل أي
صورة أخرى. وبدون `icon` يُعرض الحرف الأول من الصف.

وسلوك التصنيف المخصص:

- معرّفه في التصنيف (taxonomy) هو `addon:<id>` (`addon:artcraft`)، فلا يمكن أن
  يتعارض مع معرّف AppStream (الذي قد يكون `artcraft` نفسه).
- تُدرج التصنيفات المخصصة **قبل** تصنيفات AppStream، بترتيب الملفات
  (المجلدات). وأعضاؤها هي حزم الإضافات التي تسمّيها؛ ولا يمكن لأي شيء آخر
  أن يكون عضوًا.
- التصنيف الذي لا أعضاء له لا يُعرض، تمامًا كتصنيف AppStream الفارغ.
- التصنيف المخصص يفوز عندما يساوي معرّفه أو عنوانه معرّف أو عنوان AppStream.
- قوائم حزم الإضافات بداخله تتبع القواعد المعتادة: تُحذف الحزم المخفية،
  وتُعرض الإدخالات المثبّتة أولًا ثم بترتيب A-Z.

راجع [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md) لمعرفة كيف تنضم إضافة إلى
تصنيف، و`data/pacman/addon_categories/artcraft/` لمثال كامل.

### الحزم المخفية

الأقسام الثلاثة كلها تحذف الحزم المدرجة في `data/pacman/hidden_packages.json` أو
`~/.config/tux-store/hidden_packages.json` قبل حساب الأعداد. وبالنسبة
للتصنيفات، يُفحص عنوان العرض من AppStream إضافةً إلى اسم الحزمة. انظر
[HIDDEN_PACKAGES.md](HIDDEN_PACKAGES.md).

## الرسائل والتخزين المؤقت

| الطلب | الجواب |
|---|---|
| `TaxonomyRequested` | `TaxonomyReady { taxonomy }` — كل صفوف الأقسام الثلاثة |
| `TaxonomySectionRequested { kind }` | `TaxonomySectionReady { kind, entries }` — هذا القسم فقط |
| `TaxonomyPackagesRequested { kind, id }` | `TaxonomyPackagesReady { kind, id, title, subtitle, packages }` |

لا تكتشف الواجهة التصنيف (taxonomy) عند بدء التشغيل. بل تطلب قسمًا عند أول
فتح لصفحته (`TaxonomySectionRequested`) وتخزّنه مؤقتًا لكل `TaxonomyKind`؛
وتبقى الأقسام الأخرى مماسّة حتى يفتحها المستخدم. ولا يزال `TaxonomyRequested`
موجودًا للمتصلين الذين يحتاجون فعلًا إلى الأقسام الثلاثة مرة واحدة، ولخيار
`--dump-taxonomy`.

يحمل `TaxonomyReady` الحقول `repositories` و`groups` و`categories`، إضافةً
إلى `raw_categories` (كل معرّف AppStream خام وعدد مكوّناته) و`category_source`.
تعرض الواجهة قائمة واحدة للقسم النشط؛ ويمكن توسيع العائلات في مكانها. وعند
فتح إدخال في قسم، تكون القائمة مُقسَّمة إلى صفحات في الواجهة لا في الخلفية.

يُسقط التصنيف المخزَّن مؤقتًا بعد `OperationFinished` و`ScriptEnded` و
`EngineChanged`؛ ويُعيد الطلب التالي بناءه كي تكون أعداد المثبّتة وعضوية
التصنيفات محدَّثة.

## فحص النتيجة

```bash
tux-store --dump-taxonomy
```

يُبني هذا التصنيف تمامًا كما يبنيه المتجر ويطبع `Taxonomy` بصيغة JSON،
يتبعه ملخّص من سطر واحد على stderr (عدد المستودعات وصفوف المجموعات
والتصنيفات والمصدر والزمن المستغرق). وتظهر تصنيفات الإضافات المخصصة في
`categories` بمعرّفها `addon:<id>` وأيقونتها `addon-category-<id>`. وهي أسرع
طريقة للتحقق مما يُبلّغ عنه جهاز فعلي قبل تغيير الكود أو التوثيق.
