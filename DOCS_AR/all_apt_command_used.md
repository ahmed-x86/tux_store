# كل استخدامات apt في المشروع

> النسخة الإنجليزية: [DOCS/all_apt_command_used.md](../DOCS/all_apt_command_used.md).

ملف تحميل/مراجعة واحد يجمع **كل موضع يتعامل مع apt/dpkg** في Tux Store. إنه
النظير العربي/الإنجليزي لملف [all_pacman_command_used.md](all_pacman_command_used.md):
ذاك هو الخريطة *قبل* المُكيّف، وهذا خريطة ما يستدعيه المُكيّف ويقرأه فعليًا الآن.

> نطاق العدّ: الكود المصدري (`crates/`)، والبيانات المُرسَلة (`data/`)،
> والتغليف والبناء (`packaging/`، `.github/`). استُبعدت `target/` و `.git/`.
> أرقام الأسطر من وقت كتابة هذا التقرير وقد تتغيّر.

---

## 1. خريطة سريعة

| السطح | الملف | ما يفعله |
|---|---|---|
| مشغّل الأوامر | `crates/tux-apt/src/runner.rs:29` | `run(program, args, timeout)` → `Captured { stdout, stderr, code, timed_out }` مع `LC_ALL=C` و`LANG=C` و`DEBIAN_FRONTEND=noninteractive`، وقارئين للأنابيب ومهلة قاطعة |
| محلّل deb822 | `crates/tux-apt/src/info.rs:12` | يقسّم مقاطع `apt-cache show` و dpkg `status`، ويفكّ أسطر التكملة، ويقرأ `Installed-Size` (KiB) و`Size` (بايتات) و`Depends` وقاعدة الحزمة الوصفية |
| الاستعلامات | `crates/tux-apt/src/queries.rs` | `apt-cache show --no-all-versions` و`apt-cache search` و`apt-get -s install` (محلّل سطور Inst) و`apt-get -s upgrade` و`dpkg-deb --field` |
| قاعدة البيانات المحلية | `crates/tux-apt/src/localdb.rs:52` | قراءة `/var/lib/dpkg/status` و `/var/lib/apt/extended_states` مباشرة — دون تشغيل أي عملية |
| التصنيف/المستودعات | `crates/tux-apt/src/taxonomy.rs:41` | قراءة `/etc/apt/sources.list` و `/etc/apt/sources.list.d/*.list` / `*.sources`؛ وقسم Groups يبقى فارغًا |
| تحليل التقدّم | `crates/tux-apt/src/progress.rs:54` | يحوّل أسطر إخراج apt/dpkg إلى نسبة 0..1 رتيبة، بسقف 98% |
| مقارنة الإصدارات | `crates/tux-apt/src/vercmp.rs:6` | مقارنة Debian `epoch:upstream-revision`، و `~` يأتي قبل كل شيء |
| المعاملات | `crates/tux-apt/src/transaction.rs:76` | يحوّل `Operation` إلى أوامر apt/dpkg ويشغّلها عبر `pkexec script -qec` على pty |
| القدرات | `crates/tux-abi/src/backend.rs:155` | `Capabilities::APT` — ما يستطيع apt فعله وما لا يستطيع |
| التوجيه | `crates/tux-search/src/lib.rs`، `crates/tux-install/src/lib.rs:157` | عند `BackendKind::Apt` تُجابة الطلبات عبر `tux_apt::*` بدل `tux_libalpm::*` |
| الوحدة الاختيارية | `crates/tux-apt-module/src/lib.rs:26` | cdylib باسم `libtux_apt.so`، يُصدّر وحدة الناقل `"apt"` |
| بيانات البيانات (metadata) | `data/pacman/*.json`، `data/pacman/special_case_packages/`، `data/pacman/screenshots/` | حقول `package_manager` ومجلد `data/apt/` تحت `data/` |
| التغليف | `packaging/build-portable.sh:33`، `:50` | يشحن كل `libtux_*.so`، بما فيها `libtux_apt.so` الاختيارية، في الأرشيف و `.deb` |

---

## 2. الحزمتان الجديدتان

- **`crates/tux-apt`** — `[lib] crate-type = ["rlib"]`، تُرتبط بـ `tux-search`
  و `tux-install`. وحداتها العامة: `runner` و `info` (محلّل deb822) و `localdb`
  (قارئ dpkg status) و `queries` و `taxonomy` و `progress` و `vercmp` و
  `transaction`. إنها مكتبة عادية (بلا ناقل رسائل وبلا FFI) حتى يمكن اختبارها
  كوحدات مثل `tux-pacman`.
- **`crates/tux-apt-module`** — `[lib] crate-type = ["cdylib"]`، تُنتج
  `libtux_apt.so` الاختيارية. تستخدم `tux_abi::export_module!(AptModule, "apt")`
  ولا تُعلن على الناقل سوى أن مُكيّف apt مثبّت (تسجّل عند `Message::UiReady`).
  كل العمل الحقيقي يحدث في مكتبة `tux-apt` rlib المرتبطة بـ `tux-search` /
  `tux-install`. المضيف يعامل كل `libtux_*.so` كملف اختياري، لذا يمكن لتثبيت
  pacman فقط حذف هذا الملف والعمل كما كان.

لا يوجد أي كود مُكيّف apt داخل `tux-ui` ولا داخل محرك السكربتات.

---

## 3. الأوامر المباشرة — `tux-apt/src/queries.rs`

كل استدعاء يمرّ عبر `runner::run(..)` بالميزانيات نفسها التي يستخدمها tux-pacman:
`T_INFO=10s` و `T_PLAN=20s` و `T_SEARCH=8s` و `T_LIST=15s` و `T_CHECK=60s`.
لا يُحلَّل أمر `apt` نفسه (واجهته غير مستقرة)، بل تُستخدم `apt-cache` و
`apt-get` و `dpkg-deb` والقراءة المباشرة للملفات فقط.

| السطر | الأمر | الواجهة | الغرض |
|---:|---|---|---|
| 29 | `apt-cache show --no-all-versions <names...>` | `packages_by_name` | استعلام دفعة واحدة عن كل أسماء الرئيسية/الإضافات؛ مقاطع deb822؛ الأسماء المجهولة تصبح نموذجًا `aur` (سلوك pacman محفوظ) |
| 83 | `apt-cache search <words...>` | `search` | الأسماء من أسطر `name - short description`، والتفاصيل من `apt-cache show` دفعة واحدة؛ ترتيب بالاسم المُوحَّد، ومطابقة الوصف العربي، والحد 200 — بنفس قواعد بحث pacman |
| 128 | `apt-get -s install <targets...>` | `plan_for` | خطة التثبيت الحقيقية بلا صلاحيات root؛ `-s` (محاكاة) |
| 112 | تحليل `Inst <pkg> [oldver] (<newver> <repo> [<arch>])` | `plan_names` | مجموعة الحزم المخطّطة؛ أسطر الملخّص (`Need to get`، `After this operation`) مجرد إجماليات ولا تُحلَّل |
| 142 | `apt-cache show --no-all-versions <planned...>` | `show_many` | دفعة واحدة تعطي `Installed-Size` (KiB) و `Size` (بايتات التنزيل) لكل حزمة مخطّطة — نفس الشكل ذي الخطوتين في pacman بين `-Sp` و `-Si` |
| 157 | الخطة + show، أو خطة الأعضاء للحزمة الوصفية | `details` | يملأ `app_size` و `installed_deps` و `new_deps` و `total_download` و `total_installed` و `net_upgrade` و `dependencies` و `is_meta` و `members` و `plan_ok` |
| 239 | قراءة dpkg status مباشرة | `installed_packages` | الحزم المثبّتة صراحةً فقط (تُستبعد التبعيات المثبّتة تلقائيًا) |
| 255 | `apt-get -s upgrade` | `updates` | أسطر `Inst` تتحول إلى `UpdateEntry { name, old_version, new_version }` |
| 282 | — | `downgrades` | فارغة عمدًا الآن (انظر القسم 11) |
| 292 | `dpkg-deb --field <path> Package Version Installed-Size` | `local_package` | بيانات ملف `.deb` محلي مطلق وموجود (مقابل `.pkg.tar.*` في pacman) |

يجب أن تبقى رايات الخطة ورايات التثبيت الحقيقي متطابقة (خصوصًا Recommends التي
يثبّتها apt افتراضيًا). محلّل `Inst` مقصود به الضيق: يستخرج الأسماء فقط من
إخراج المحاكاة.

---

## 4. قراءة قاعدة البيانات المحلية دون عملية apt/dpkg

- `/var/lib/dpkg/status` (`localdb::status_path`): مقاطع deb822؛ تُعد الحزمة
  مثبّتة فقط إذا كان `Status: install ok installed` (تُستبعد مدخلات مثل
  `deinstall ok config-files` و `half-installed`). الحقول المستخدمة:
  `Package` و `Version` و `Installed-Size` (KiB → بايتات) و `Description` و
  `Section` و `Depends` و `Architecture`.
- `/var/lib/apt/extended_states` (`localdb::auto_set`): `Auto-Installed: 1`
  يعني أن الحزمة ثبّتت كتبعية — وهو مكافئ `%REASON%` في pacman. وغياب الإدخال
  يعني "مثبّتة صراحةً".
- تعدد المعماريات (multiarch): الاسم نفسه قد يظهر لأكثر من معمارية؛ `map_all()`
  يفتاح حسب الاسم ويفوز بالنسخة الأصلية (native).
- `info::parse_stanzas()` يتعامل مع المقاطع المفصولة بأسطر فارغة، ويفكّ أسطر
  التكملة (مسافة أو tab في بداية السطر) إلى قيمة واحدة.

المستفيدون: `queries.rs` (راية التثبيت، الاحتياط في التفاصيل، قائمة المثبّتة)،
و `search` (تحديث راية التثبيت)، و `taxonomy.rs` (عدد المثبّتة المعروض على صفوف
المستودعات). وبذلك نحتفظ بخاصية «اقرأ قاعدة البيانات مباشرة، بلا عملية فرعية»
الموجودة في `localdb.rs` الخاص بـ pacman.

---

## 5. القدرات وكشف الخلفية

`crates/tux-abi/src/backend.rs:155` يعرّف `Capabilities::APT`:

| الميزة | apt |
|---|---|
| `search` و `details` و `install` و `remove` | نعم |
| `updates` و `system_upgrade` | نعم |
| `installed_list` | نعم |
| `taxonomy_repositories` و `categories` | نعم |
| `addons` | نعم |
| `taxonomy_groups` | **لا** — apt لا يملك مجموعات حزم |
| `downgrade` | **لا** بعد — يحتاج أهدافًا صريحة `pkg=version` |

و `Backend::new(BackendKind::Apt)` يختار هذه المجموعة، فأصبح apt خلفية حقيقية
ولم يعد يعرض إشعار «الإضافات فقط». ويُبقي `crates/tux-backend/src/lib.rs`
المتغير `TUX_BACKEND` في المقدمة ويتحقق من وجود المدير (`apt-get` / `apt` في
`$PATH`، أو وجود `/var/lib/dpkg/status`)؛ وإلا يُعرض إشعار ويعمل الكشف
التلقائي. والكشف التلقائي لا يزال يفضّل pacman، ثم apt، ثم dnf / zypper /
nix. الواجهة تقرأ `Backend` / `Capabilities` فقط ولا تشغّل أي أمر apt.

---

## 6. بيانات البيانات والنسخ الخاصة بكل خلفية

- `crates/tux-abi/src/package_manager.rs` أصبح **مشتركًا بين كل ملفات
  البيانات**، لا السكربتات وحدها: `PackageManager` هو `pacman` أو `apt` أو
  `dnf` أو `any`، و `PackageManagers` يقبل قيمة واحدة أو قائمة من 1..=3
  (`any` لا يُدمج مع غيره). وغياب الحقل يعني `pacman` كما كان، فالملفات
  القديمة تعمل بلا تغيير.
- `crates/tux-abi/src/paths.rs` (`for_backend`) يوجّه طلبات apt إلى مجلد
  `data/apt/` تحت `data/`؛ أمّا `data/pacman/` و`data/scripts/` المشتركة
  فتبقى كما هي. ومن الأمثلة المُرسَلة:
  `data/apt/categories.json` و `data/apt/hidden_packages.json` و
  `data/apt/group-families.json` و `data/apt/images/remote_images.json` و
  `data/apt/images/icons/custom_icons.json`.
- تحمل بيانات لقطات الشاشة خريطة لكل خلفية، مثل:
  `"packages": {"pacman": null, "apt": "kdenlive"}` في شجرة apt؛ الأسماء تقريبية
  من عالم Debian/Ubuntu وليست قيمًا فارغة.
- تحمل فئات الإضافات (`data/pacman/addon_categories/`) والحزم ذات الحالات الخاصة
  (`data/pacman/special_case_packages/`) الحقل `package_manager`، فلا تظهر إلا مع
  الخلفية المطابقة. والسكربتات تستخدم الحقل نفسه عبر
  `load_all_for(backend.kind)`.

أسماء الأرفف المختارة هي أسماء Debian في نسخ apt؛ وأي اسم لا يستطيع apt حلّه
يصبح نموذجًا موسومًا `aur` بدل أن يكسر الرف.

---

## 7. المعاملات ذات الصلاحيات — `tux-apt/src/transaction.rs`

يحوّل `command_for()` كل `Operation` إلى argv. البادئة المشتركة:
`env LC_ALL=C DEBIAN_FRONTEND=noninteractive APT_LISTCHANGES_FRONTEND=none NEEDRESTART_MODE=a`
— وتُضبط **داخل** الأمر الداخلي لأن `pkexec` يُعيد ضبط البيئة. وتُعالَج
تضاربات ملفات الإعداد بـ
`-o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold`.

| `Operation` | الأمر |
|---|---|
| `Install { name }` | `apt-get -y -o …force-confdef -o …force-confold install -- <name>` |
| `Remove { name, mode }` | انظر أدناه |
| `SystemUpgrade` | `sh -c "apt-get -y -o … update && apt-get -y dist-upgrade"` |
| `SystemDowngrade` | `apt-get -y --allow-downgrades install` (لا توجد مدخلات بعد) |
| `Downgrade { packages }` | `apt-get -y --allow-downgrades install <packages…>` (الإصدارات الصريحة مقصودة) |
| `InstallFile { path }` | `apt-get -y install <path>` (ملف `.deb` مطلق، فتُحَلّ الاعتماديات) |

أنماط الإزالة (`crates/tux-abi/src/message.rs`):

| النمط | الأمر |
|---|---|
| Basic | `apt-get -y remove -- <name>` |
| Reset | `apt-get -y purge -- <name>` |
| Clean | `apt-get -y remove --auto-remove -- <name>` |
| Force | `dpkg --remove --force-depends -- <name>` |
| Complete | `apt-get -y purge --auto-remove -- <name>` |

التنفيذ يتبع مسار pacman: root ← `script -qec <inner> /dev/null`، وإلا
`pkexec script -qec <inner> /dev/null`؛ كل وسيط يمرّ عبر `shell_quote`، و `script`
يوفر pty حتى يتدفّق الإخراج حيًا. وتستخدم `pump()` من
`tux_abi::stream::{Utf8Stream, LineSplitter}` — لذا يفصل كل من `\n` **و** `\r`
الأسطر — وتزيل متتاليات ANSI في متتبّع التقدّم، وتُصدر
`TxEvent::Output` / `TxEvent::Progress` إلى `tux-install`، الذي يمرّرها كـ
`Message::OperationOutput` / `OperationProgress`. ولا تصل الواجهة إلى 100%
إلا عند رمز خروج حقيقي 0.

---

## 8. مراحل تقدّم apt — `tux-apt/src/progress.rs`

معالم التثبيت/الترقية: `Reading package lists` (1%) و `Building dependency
tree` (2%) و `Reading state information` (3%) و «additional/new packages will
be installed» (5–6%) و `Need to get` (45%) و `Selecting previously unselected
package` (55%) و `Preparing to unpack` (60%) و `Unpacking` (65%) و `Setting up`
(80%) و `Processing triggers for` (96%). وتدفع أسطر `Get:` / `Hit:` نطاق
التنزيل 5→50%، و `Fetched` تضبط 50%، و `Setting up` تدفع 70→96%. وللإزالة
جدولها الخاص (`Removing` ← 65%).

المتتبّع رتيب، ولا يُصدر فوق سقف 98%، ولا تنخفض قيمته — وهو العقد نفسه الذي
يتبعه محلّل تقدّم pacman.

---

## 9. قاعدة الحزم الوصفية ومجموعات الحزم

`info::is_meta()` هي القاعدة الوحيدة، **بلا قائمة أسماء ثابتة**:

```
Section == "metapackages"
OR (Installed-Size <= 8 KiB AND Depends غير فارغ)
```

يأخذ `depends_names()` البديل الأول من كل تبعية مفصولة بفاصلة، ويُسقط قيود
الإصدار ومؤهّلات المعمارية، ويُستخدم لأعضاء الحزمة الوصفية وللكشف في الحزم
المثبّتة. وإذا كانت خطة الحزمة الوصفية المثبّتة فارغة، يحلّ `details()` الخطة
من أعضائها المباشرين ويعرضهم كصفوف `MetaMember` — وهي الواجهة نفسها المستخدمة
مع pacman.

apt لا يملك مجموعات حزم (فمهام tasksel هي بدورها حزم وصفية)، لذا
`taxonomy_groups = false`، ولا تسرد `tux-apt::taxonomy` سوى المستودعات من
`sources.list` / `sources.list.d`.

---

## 10. الاختبارات والشواهد

يغطّي `cargo test` المُكيّف داخل `crates/tux-apt`:

| الملف | الاختبارات |
|---|---|
| `info.rs` | `deb822_fixture` و `meta_detection` — فكّ المقاطع، أحجام KiB/بايت، قواعد `Depends`، وفرعاي قاعدة الوصفية |
| `localdb.rs` | `parses_status` — مثبّت مقابل `deinstall ok config-files`، والإصدار والحجم والتبعيات |
| `queries.rs` | `parses_inst_lines` — محلّل `Inst` على إخراج `-s install` محاكى |
| `taxonomy.rs` | `parses_one_line_sources` — سطر `deb http://archive.ubuntu.com/ubuntu jammy main` |
| `progress.rs` | `monotonic_and_capped` — نصّ كامل بـ `Get:` / `Fetched` / `Unpacking` / `Setting up` / triggers |
| `vercmp.rs` | `debian_rules` — epochs و `~` والمراجعات و `+b1` والأصفار البادئة |

ويُسجّل تعليق وحدة `info.rs` مصدر الشواهد: **كل الشواهد مأخوذة من مخرجات
حقيقية لـ `apt-cache show` و dpkg `status` على Ubuntu 22.04** (مثل مقطع
`curl 7.81.0-1ubuntu1.30` ومدخل `bash 5.1-6ubuntu1.1` في status).

---

## 11. ما لم يُنجز بعد

هذه هي المراحل المتبقية من `.agent/pacman_to_apt.md`:

- **مُكيّف dnf** — لا يزال dnf / zypper / nix يعملون بـ `Capabilities::ADDONS_ONLY`.
- **تخفيض إصدار apt** — `Capabilities::APT.downgrade = false` و
  `queries::downgrades()` تُعيد قائمة فارغة. شكل أمر المعاملة
  (`--allow-downgrades` بإصدارات صريحة) موجود، لكن لا يوجد كاشف
  مثبّت-مقابل-Candidate (`apt-cache policy`) يغذّيه.
- **مجموعات apt** — لا يوجد قسم Groups مع apt؛ `taxonomy_groups = false`.
- **نسخ سكربتات apt** — `data/scripts/` لا يزال موسومًا `pacman` (أو `any`)؛
  ولا تظهر على apt إلا سكربتات `any`. نسخ كل سكربت الخاص بـ apt غير مضمّنة بعد.
- **مسارات إيصالات apt** — إيصالات التثبيت لا تزال تسجّل أسماء الحزم كما كانت؛
  التسجيل/التحقق الخاص بـ apt لتدفّق الإزالة لم يُنجز بعد.

ومن المتبقي أيضًا من الخطة الأصلية: مصفوفة حاويات Debian/Ubuntu كاملة، ومحرك
libapt داخل العملية (apt يبقى قصدًا على محرك Direct)، وروابط ويب مشتقّة من
`sources.list` بدل `pacman.conf`.

---

## 12. الخلاصة

| السطح | pacman | apt |
|---|---|---|
| المشغّل | `tux-pacman::runner::run_pacman` | `tux-apt::runner::run` (نفس `Captured`) |
| المعلومات | `-Si` بصيغة key/value | مقاطع deb822 (`info.rs`) |
| المثبّتة محليًا | `/var/lib/pacman/local/**/desc` | `/var/lib/dpkg/status` + `extended_states` |
| الخطة | `pacman -Sp` | `apt-get -s install` + محلّل `Inst` + `apt-cache show` |
| التحديثات | `checkupdates` / `-Qu` | `apt-get -s upgrade` |
| المستودعات | `pacman.conf` + `-Sl` | `sources.list(.d)` |
| الترقية/الإزالة | `pacman -Syu / -R…` على pty | `apt-get / dpkg` عبر `pkexec script -qec` |
| التقدّم | مراحل pacman | مراحل apt/dpkg، بعقد 98% نفسه |

> القاعدة الذهبية لم تتغيّر: كل ما يعرف مدير الحزم محصور في طبقة المُكيّف
> (`tux-pacman`/`tux-libalpm`/`tux-backend` لـ Arch، و `tux-apt` +
> `tux-apt-module` لـ apt، إضافة إلى مُكيّفي `tux-search` / `tux-install`
> الخفيفين). الواجهة ومحرك السكربتات لا يعرفان شيئًا عن أوامر مدير الحزم.
