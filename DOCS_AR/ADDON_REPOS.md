> ترجمة عربية لملف [DOCS/ADDON_REPOS.md](../DOCS/ADDON_REPOS.md). تبقى الأوامر والمسارات وأسماء الملفات كما هي.

# مستودعات الإضافات

الملفات: `crates/addon-repos/` (النموذج والتحميل والتجميع)،
`crates/tux-prime-package-manager/src/addon_repos_engine.rs` (الطبقة التي تضيفها إلى القائمة الجانبية)،
`data/{pacman,apt,dnf}/addon-repos/ahmed-x86/`،
`data/scripts/{crabdisk,nazra}*-id-1.json` (+ مجلداتها)

**مستودع الإضافات** مجموعة من حزم الإضافات مبنية من البيانات: نظير مستودع الحزم للإضافات. يُعرَّف بملف JSON صغير، وأعضاؤه هم حزم الإضافات التي تسمّيه، ويظهر في قسم **Repositories** في القائمة الجانبية بعنوانه وصورته.

```text
data/pacman/addon-repos/ahmed-x86/
├── ahmed-x86.json
└── ahmed-x86.png          ← الصورة المعروضة في صفحة المستودعات
data/apt/addon-repos/ahmed-x86/   ← الملف والصورة نفسهما (شجرة apt)
data/dnf/addon-repos/ahmed-x86/   ← الملف والصورة نفسهما (شجرة dnf)
data/scripts/
├── crabdisk-id-1.json     ← "repo": "ahmed-x86"
├── crabdisk-apt-id-1.json
├── crabdisk-dnf-id-1.json
├── nazra-id-1.json
├── nazra-apt-id-1.json
└── nazra-dnf-id-1.json
```

## مكان واحد: `tux-prime-package-manager`

مستودعات الإضافات تُضاف **فقط** من `tux-prime-package-manager`: يلفّ
`AddonReposEngine` محرك الـ backend المختار ويمرّر كل نداء كما هو، ما عدا التصنيف
(taxonomy):

- `taxonomy_section(Repository)` يعيد مستودعات الإضافات أولًا ثم مستودعات الـ backend؛
- `taxonomy()` يفعل الشيء نفسه للقائمة الجانبية الكاملة؛
- `taxonomy_packages(Repository, "addon-repo:<id>")` يجيب عنه `addon-repos` بحزم
  الإضافة الخاصة بالمستودع بدل الوصول إلى backend؛
- أي معرّف آخر يُمرَّر إلى الـ backend كما هو.

لا يستورد أي محوّل مدير حزم (`tux-pacman`، `tux-libalpm`، `tux-apt`، `tux-dnf`)
المكتبة `addon-repos` ولا يعرف بوجود مستودعات الإضافات. لذلك تبقى إضافة مدير حزم
جديد أمرًا محصورًا في تنفيذ `PackageEngine` مرة واحدة. وكل من `build_engine`
و`build_alternative_engine` يعيد المحرك مغلّفًا، فتبقى مستودعات الإضافات موجودة بعد
تبديل المحرك من الإعدادات.

## ملف JSON للمستودع

`data/pacman/addon-repos/ahmed-x86/ahmed-x86.json` (وشجرتا apt وdnf تحملان الملف نفسه):

```json
{
  "schema": 1,
  "id": "ahmed-x86",
  "title": "Ahmed X86",
  "description": "Apps and add-ons published by ahmed-x86 on GitHub, such as CrabDisk and Nazra.",
  "icon": { "file": "ahmed-x86.png" },
  "package_manager": ["pacman", "apt", "dnf"]
}
```

| المفتاح | مطلوب | المعنى |
|---|---|---|
| `schema` | لا | `1` (الإصدار الوحيد) |
| `id` | نعم | اسم المجلد: حروف صغيرة وأرقام و`- _ . +` فقط (حتى 64) |
| `title` | نعم | اسم الصف في صفحة المستودعات (1–80 حرفًا) |
| `description` | لا | جملة واحدة عن المستودع |
| `icon` | لا | مصدر صورة الصف، انظر أدناه |
| `package_manager` | لا | أي backends ينطبق عليها (الغياب = `pacman`) |

`icon` يسمّي **مصدرًا واحدًا فقط**، مثل أيقونة تصنيف الإضافات:

| المفتاح | الصورة المصغّرة |
|---|---|
| `file` | ملف `.svg` / `.png` / `.ico` **بجوار JSON** (اسم ملف مجرد) |
| `url` | رابط `https://` عادي على مضيف موثوق، يُنزَّل مرة ويُخزَّن مؤقتًا |
| `flathub` | **معرّف تطبيق** Flathub فقط (`org.gnome.Builder`)؛ والمتجر يبني رابط الأيقونة نفسه |

تُطلب الصورة تحت المفتاح `addon-repo-<id>`، فتخزّنها وحدة الصور المصغّرة كأي صورة أخرى. وبدون `icon` يعرض الصف حرفه الأول.

## التحميل

`addon_repos::load_all_for(kind)` يقرأ:

1. `<backend data root>/addon-repos/` (المشحونة: `data/pacman/` أو `data/apt/` أو
   `data/dnf/`، وتُثبَّت في `/usr/share/tux-store/<backend>/addon-repos/`)؛
2. `~/.config/tux-store/addon-repos/` (الخاصة بالمستخدم).

القواعد، وهي نفس قواعد تصنيفات الإضافات:

- مستودع واحد = مجلد واحد يحتوي `<folder>.json` (أو ملف `.json` واحدًا بالضبط).
- أول مستودع بمعرّف معيّن يفوز؛ فيمكن لمجلد المستخدم إضافة مستودع لكن لا استبدال مشحون.
- الملف الذي يفشل تحققه يُتجاهل ويُسجَّل؛ ويستمر المتجر في العمل.
- تُتجاهل المستودعات التي لا يدعم `package_manager` الخاص بها الـ backend النشط.
  و`ahmed-x86` يذكر الثلاثة، فيظهر في كل شجرة بإضافات ذلك الـ backend فقط.

## العضوية

تنضم الإضافة إلى مستودع بمفتاح واحد في أعلى ملف JSON الخاص بها:

```json
"repo": "ahmed-x86"
```

- الإضافة تنتمي إلى **مستودع واحد على الأكثر**؛ و`repo` الفارغ أو الغائب يعني لا شيء.
- المعرّف يجب أن يكون معرّف مستودع صالحًا (نفس قاعدة اسم المجلد).
- لا توجد قائمة حزم مركزية: العضوية في كل إضافة، تمامًا مثل `category` / `categories`.
- تُحذف الحزم المخفية (`hidden_packages.json`) قبل بناء العدادات والقوائم.

## ما يراه المستخدم

- في **Repositories** تُعرض مستودعات الإضافات أولًا: المعرّف `addon-repo:ahmed-x86`،
  والعنوان **Ahmed X86**، والشارة **Add-on repository**، والوصف الفرعي
  `N packages · M installed`، وصورة `ahmed-x86.png`.
- المستودع المُعلَن يظهر دائمًا حتى لو لم تكن له إضافات بعد (فمستودع الحزم يظل
  مستودعًا ولو كان فارغًا).
- فتحه يعرض حزم الإضافات الخاصة به (المثبّتة أولًا ثم أبجديًا). والضغط على واحدة
  يفتح صفحة الإضافة العادية، مع عمل Install / Update / Uninstall كالعادة.
- المستودع بلا أعضاء يفتح قائمة فارغة؛ ويمكن للإضافات الانضمام إليه لاحقًا بإضافة
  معرّفه إلى `repo` الخاص بها.

## مستودع `ahmed-x86` المشحون

| معرّف الإضافة | الـ backend | التطبيق | الملف المختار | الحزمة المثبّتة |
|---|---|---|---|---|
| `crabdisk-id-1` | pacman | CrabDisk | `crabdisk-<v>-1-x86_64.pkg.tar.zst` | `crabdisk` |
| `crabdisk-apt-id-1` | apt | CrabDisk | `crabdisk_<v>_amd64.deb` | `crabdisk` |
| `crabdisk-dnf-id-1` | dnf | CrabDisk | `crabdisk-<v>-1.x86_64.rpm` | `crabdisk` |
| `nazra-id-1` | pacman | Nazra | `nazra-<v>-1-x86_64.pkg.tar.zst` | `nazra` |
| `nazra-apt-id-1` | apt | Nazra | `nazra_<v>_amd64.deb` | `nazra` |
| `nazra-dnf-id-1` | dnf | Nazra | `nazra-<v>-1.fc45.x86_64.rpm` | `nazra` |

يظهر فقط متغيّر الـ backend النشط (`package_manager`)، ولكل صفحة زر رابط **GitHub releases**.

## ماذا يفعل التشغيل

الستة سكربتات تتشارك أسماء الخطوات وأسماء ملفات المساعدة نفسها؛ والثوابت في أعلى كل ملف شِل تحدد التطبيق والـ backend ونمط الملف.

1. **الفحص المسبق** (`preflight.sh`) يتطلب `x86_64` وأدوات الـ backend
   (`curl` و`bsdtar` و`pacman` و`pkexec` · `curl` و`dpkg` و`apt-get` و`pkexec` ·
   `curl` و`rpm` و`dnf` و`pkexec`) والوصول إلى GitHub.
2. **معلومات الإصدار** (`release-info.sh`) سكربت صغير بذاكرة مؤقتة:
   - `tag` ينفّذ **طلب HEAD واحدًا** على
     `https://github.com/<owner>/<repo>/releases/latest` ويقرأ ترويسة
     `Location:` (بلا سلسلة تحويلات، وبلا API، وبلا حد للطلبات)؛
   - `asset` يقرأ صفحة `releases/expanded_assets/<tag>` العامة مرة واحدة ويختار أول
     ملف يناسب الـ backend (`.pkg.tar.zst` مع `x86_64|any`، و`.deb` مع `amd64|all`،
     و`.rpm` مع `x86_64|noarch`)؛
   - `size-mb` ينفّذ طلب HEAD واحدًا على الملف لأجل `Content-Length`.
   كل شيء يُخزَّن في
   `${XDG_CACHE_HOME:-~/.cache}/tux-store/ahmed-x86/<app>-<backend>-release`،
   فأول فتح للصفحة يكلّف ثوانٍ قليلة على الأكثر وكل فتح بعدها فوري. والوسم ينتهي
   بعد 5 دقائق ليظهر الإصدار الجديد سريعًا. و`tag` يملأ أيضًا `version` الديناميكي
   في الصفحة، و`size-mb` يملأ حجم التنزيل؛ وحجم المثبّت يأتي من قاعدة بيانات الحزم
   بعد تثبيت التطبيق (`installed-size.sh`).
3. **التنزيل** (`download-package.sh`) يجلب الملف بـ `curl -#` إلى مجلد المخبأ نفسه؛ ومخرجات `NN%` تحرّك شريط التقدم.
4. **قراءة الحزمة الحقيقية** (`read-package-name.sh`، `read-package-version.sh`):
   - pacman: `.PKGINFO` داخل الأرشيف بـ `bsdtar`؛
   - apt: `dpkg-deb -f` (`Package` و`Version`)؛
   - dnf: `rpm -qp --qf` (`%{NAME}` و`%{VERSION}-%{RELEASE}`).
   لا شيء يُخمَّن من اسم الملف أو الوسم.
5. **التثبيت** بعد حوار تأكيد يعرض الاسم والإصدار، بصلاحية الجذر عبر pkexec:
   - pacman: `pacman -U --noconfirm <file>`؛
   - apt: `apt-get install -y --no-install-recommends <file>` مع
     `DEBIAN_FRONTEND=noninteractive`؛
   - dnf: `dnf install -y <file>`.
   ويُحذف الملف المنزّل بعدها.
6. **التسجيل** في إيصال التثبيت، ثم إنهاء بـ `"mark": "installed"`.

لا يوجد مفتاح `update`، لذلك **التحديث يعيد تشغيل تدفق التثبيت** بالإجابات المحفوظة
(ترقية آمنة للتكرار). وتعرض الصفحة **Update** عندما يكون أحدث وسم أحدث من
`installed_version` المسجّل. و**الإزالة** تحذف الحزم المسجّلة التي ما زالت مثبّتة فقط
(`pacman -Rns` · `apt-get purge` · `dnf remove`).

| الحالة | ما يراه المستخدم |
|---|---|
| ليس x86_64، أو أداة ناقصة، أو لا إنترنت | **Cannot continue** مع نص الفحص المسبق |
| لا يوجد إصدار / GitHub غير قابل للوصول | **Could not read the latest release** |
| الإصدار بلا حزمة لهذا الـ backend | **No Arch package found** (الحوار نفسه بصياغة الـ backend) |
| التنزيل تالف أو ليس حزمة صالحة | **The package looks broken** |
| المدير يرفض التثبيت | **Installation failed** مع مخرجاته |

## إضافة مستودع أو تطبيق آخر

المستودع الجديد مجلد تحت `addon-repos/` في كل backend فيه `<id>.json` وصورته؛ وتنضم الإضافات إليه بـ `"repo": "<id>"`. ولتطبيق آخر من الناشر نفسه، انسخ JSON إضافة ومجلدها لكل backend، وغيّر المستودع في `release-info.sh`، واسم ملف المخبأ في `prepare-download.sh`، وسكربتات قراءة الحزمة وإزالتها، والبيانات الوصفية (`id` و`title` و`description` و`keywords` و`top_button`).
