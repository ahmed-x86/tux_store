# كل استخدامات pacman في المشروع

> النسخة الإنجليزية: [DOCS/all_pacman_command_used.md](../DOCS/all_pacman_command_used.md).

ملف تحميل/مراجعة واحد يجمع **كل موضع يتعامل مع pacman** في Tux Store، ليكون
مرجعًا قبل إضافة مدير حزم جديد (apt / dnf). الغرض منه: معرفة أي سطح يحتاج
مُكيّفًا بديلًا، وأي سطح يمكن إعادة استخدامه كما هو.

> نطاق العدّ: الكود المصدري (`crates/`)، والبيانات المُرسَلة (`data/scripts/`)،
> والتغليف والبناء (`packaging/`، `.github/`). استُبعدت `target/` و `.git/`.
> الأرقام بعد `:` هي أرقام الأسطر في الملف وقت كتابة هذا التقرير.

---

## 1. خريطة سريعة

| السطح | الملف | ما يفعله |
|---|---|---|
| مشغّل الأوامر | `crates/tux-pacman/src/runner.rs:24` | `run_pacman(args)` → `pacman <args>` بـ `LC_ALL=C`، مهلة، قارئان للـ stdout/stderr |
| محلّلات الإخراج | `crates/tux-pacman/src/info.rs`, `progress.rs` | تحليل مخرجات `pacman -Si/-Qi` وتحويل مراحل تقدّم pacman إلى نسبة |
| استعلامات | `crates/tux-pacman/src/queries.rs` | `-Si`, `-Ss`, `-Sp`, `-Qip`, `-Sl`, `-Qu`, `checkupdates` |
| التصنيف/المستودعات | `crates/tux-pacman/src/taxonomy.rs` | `pacman-conf`, `-Sl`, `-Sgg`, `-Qg`، وقراءة `pacman.conf` / `mirrorlist` |
| قاعدة البيانات المحلية | `crates/tux-pacman/src/localdb.rs` | قراءة `/var/lib/pacman/local/**/desc` مباشرة بدل `pacman -Q` |
| تحليل التقدّم | `crates/tux-pacman/src/progress.rs` | يقرأ مراحل إخراج pacman ويحوّلها إلى نسبة 0..1 |
| أوامر التثبيت/الإزالة | `crates/tux-libalpm/src/direct.rs:53` | يبني `pacman -S / -R… / -Syu / -Syuu / -S / -U` ويشغّلها عبر pty |
| محرك libalpm | `crates/tux-libalpm/src/libalpm/*` | يستبدل أوامر pacman باستدعاءات libalpm، لكنه يقرأ `pacman.conf` |
| بوابة المحرك | `crates/tux-libalpm/src/lib.rs` | يختار بين `Direct` (pacman) و `Libalpm` حسب إعداد Engine |
| كشف المدير | `crates/tux-prime-package-manager/src/lib.rs` | يفحص `/var/lib/pacman` أو `pacman` في `$PATH` |
| روابط الويب | `crates/tux-ui/src/links.rs:22` | يقرأ `/etc/pacman.conf` لبناء روابط الحزم (archlinux.org / AUR / `Server` للمستودع) |
| سكربتات المتجر | `data/scripts/*.sh` | 247 من 440 سكربتًا تستدعي pacman مباشرة؛ وغيرها يفحص `db.lck` و`pacman.conf` و`mirrorlist` |
| التغليف | `packaging/PKGBUILD`, `.github/workflows/release.yml` | الاعتماد على pacman وبناء الإصدار عليه |

---

## 2. الأوامر المباشرة — `tux-pacman/src/queries.rs`

كل استدعاء يمرّ عبر `runner::run_pacman(&[...], timeout)`. المهلة من الثوابت
في أعلى الملف: `T_INFO=10s`، `T_PLAN=20s`، `T_SEARCH=8s`، `T_LIST=15s`،
`T_CHECK=60s`.

| السطر | الأمر | الواجهة | الغرض |
|---:|---|---|---|
| 68 | `pacman -Si -- <names...>` | `packages_by_name` | استعلام دفعة واحدة عن كل أسماء الصفحة الرئيسية/الإضافات؛ يُحلَّل بـ `parse_info` |
| 103 | `pacman -Qip -- <path>` | `local_package` | بيانات حزمة `.pkg.tar.*` محلية (الاسم، الإصدار، الحجم) |
| 174 | `pacman -Ss -- <escaped words...>` | `search` | بحث في قواعد البيانات المتزامنة؛ الكلمات تُهرَّب كـ POSIX regex |
| 262 | `pacman -Sp --print-format "%n|%s" -- <name>` | `details` | خطة التثبيت الحقيقية (الاعتماديات + أحجام التنزيل) |
| 276 | `pacman -Si -- <planned...>` | `details` | حجم التثبيت لكل عنصر في الخطة |
| 315 | `pacman -Sl` | `repo_map` | ربط كل حزمة بمستودعها لتسمية الحزم المثبّتة |
| 344 | `pacman -Sl` | `sync_versions` | خريطة `name → (repo, version)` لكاشف الرجع للإصدار |
| 400 | `checkupdates` | `updates` | مُفضَّل: يزامن نسخة خاصة، بلا root، ولا يسبب تحديثًا جزئيًا |
| 402 | `pacman -Qu` | `updates` | بديل إذا لم يكن `pacman-contrib` متاحًا |
| 330 | `pacman -Sp -- <meta members>` | `details` (للحزم الوصفية فقط) | خطة الأعضاء المباشرين الناقصين في حزمة وصفية **مثبّتة** (دفعة واحدة) |
| 341 | `pacman -Si -- <meta members>` | `details` (للحزم الوصفية فقط) | صفوف الأعضاء (المستودع، الإصدار، الحجم) في دفعة واحدة |

الدالتان الجديدتان `plan_for()` (السطر 254) و `info_for()` (السطر 264) تحلّان
محل بناء الأمر داخل كل استدعاء تفاصيل.

موضعان آخران في نفس الملف لا يضيفان أوامر جديدة بل يعيدون استخدام ما سبق:
`installed_packages()` (السطر 358) يدمج `localdb::read_all()` مع `repo_map()` →
أي `-Sl` إضافي، و `exact()` يمرّ عبر `packages_by_name()`. أمّا
`runner::in_path("checkupdates")` (السطر 398) فيقرّر أيّ أمر تحديث يُستخدم.
و`info.rs` و `progress.rs` هما محلّلا مخرجات `-Si/-Qi` ومراحل تقدّم pacman.

ملاحظات نقل إلى apt:

- `-Si` / `-Ss` ← `apt-cache show` / `apt-cache search`.
- `-Sp` ← `apt-get -s install` أو `apt-cache depends` (لا يوجد مكافئ دقيق للأحجام).
- `-Qip` ← `dpkg-deb -I` / `dpkg -I`.
- `-Sl` ← تقسيم `sources.list` + `apt-cache policy`.
- `checkupdates` ← `apt list --upgradable` (بعد `apt update` في نسخة خاصة).

---

## 3. الأوامر المباشرة — `tux-pacman/src/taxonomy.rs`

المهلة لكل استعلام هنا `T_QUERY = 20s`.

| السطر | الاستدعاء | الغرض |
|---:|---|---|
| 39 | قراءة `/etc/pacman.d/mirrorlist` | استخراج مضيفات المرايا الرسمية (`mirrorlist_hosts`) |
| 55 | `pacman-conf --repo <repo> Server` | عناوين `Server` لمستودع معيّن (`repo_hosts`) |
| 61 | قراءة `/etc/pacman.conf` | تقسيم الملف إلى أقسام `[core]`, `[extra]`… (`pacman_conf_sections`) |
| 130 | `pacman -Sl` | بناء `SyncIndex`: كل حزم قواعد البيانات + المثبّتة، بترتيب `pacman.conf` |
| 239 | `pacman-conf --repo-list` | أسماء المستودعات بترتيب التسجيل (لا يُرتَّب أبجديًا) |
| 282 | `pacman -Sgg` | مجموعات قواعد البيانات المتزامنة |
| 283 | `pacman -Qg` | مجموعات الحزم المثبّتة محليًا (مثل `cs50`) |

`repo_is_official()` (السطر 86) يقرر رسمية المستودع بمطابقة مضيفاته مع
`mirrorlist` أو وجود `Include = /etc/pacman.d/mirrorlist` في قسمه.

---

## 4. قراءة قاعدة البيانات المحلية دون أمر pacman

`crates/tux-pacman/src/localdb.rs`:

- `db_path()` (السطر 22): `TUX_PACMAN_DBPATH` أو `/var/lib/pacman`، ثم `/local`.
- `installed_names()` (السطر 35): `readdir` واحد يعطي كل الحزم المثبّتة.
- `read_all()` / `read_one()` يقرآن `%VERSION%`, `%DESC%`, `%SIZE%`, `%REASON%`
  و(الجديد) `%DEPENDS%` من ملف `desc` لكل مجلد
  `<name>-<version>-<release>`. و `%DEPENDS%` هو ما يسمح باكتشاف حزمة
  وصفية مثبّتة دون تشغيل أي أمر pacman.
- غياب `REASON` يعني "مثبّتة صراحةً" (`explicit = true`).

المستفيدون: `queries.rs` (العلامة `installed`، التفاصيل عند فشل الخطة)،
`taxonomy.rs` (`SyncIndex.local`)، `tux-search/src/lib.rs:27` (تحديث راية
المثبّت في كاش الرئيسية)، `tux-libalpm/src/direct.rs:29` (كاشف الرجع).

مكافئ apt: `/var/lib/dpkg/status` (للحزم المثبّتة + الحالة + الحجم) و
`/var/lib/apt/lists/` (لقواعد البيانات المتزامنة).

---

## 5. عمليات التثبيت والإزالة (صلاحيات root)

### 5.1 بناء الوسائط — `tux-libalpm/src/direct.rs:53`

| `Operation` | الوسائط المولّدة |
|---|---|
| `Install { name }` | `pacman -S --noconfirm --color=never -- <name>` |
| `Remove { name, mode }` | `pacman <flag> --noconfirm --color=never -- <name>` |
| `SystemUpgrade` | `pacman -Syu --noconfirm --color=never` |
| `SystemDowngrade` | `pacman -Syuu --noconfirm --color=never` |
| `Downgrade { packages }` | `pacman -S --noconfirm --color=never -- <packages…>` |
| `InstallFile { path }` | `pacman -U --noconfirm --color=never -- <path>` |

أنماط الإزالة معرّفة في `crates/tux-abi/src/message.rs:170`:
`-R` (Basic)، `-Rn` (Reset)، `-Rs` (Clean)، `-Rdd` (Force)، `-Rns` (Complete).
ويستخدم `alpm::vercmp` في `direct.rs:28-33` لمقارنة النسخة المحلية بنسخة
المستودع، فيُكتشف أي إصدار أقدم تمامًا كما يكتشفه pacman.

### 5.2 التنفيذ

- `direct.rs:95` يأخذ الوسائط ويبني نصًا داخليًا بـ `shell_quote`.
- `direct.rs:101`: إذا كان المستخدم root ← `script -qec <inner> /dev/null`،
  وإلا ← `pkexec script -qec <inner> /dev/null`. استخدام `script` يوفّر pty
  حتى يظهر شريط تقدّم pacman حيًا.
- `crates/tux-install/src/lib.rs:150` يستدعي `tux_libalpm::run_transaction(..)`
  ويحوّل الأحداث إلى `OperationOutput/Progress/…` على ناقل الرسائل.
- `crates/tux-install/src/stream.rs:32` يقسّم الإخراج على `\n` **و** `\r`
  لأن pacman يعيد رسم شريط التقدّم في نفس السطر.
- `crates/tux-pacman/src/progress.rs` يتعرّف على مراحل pacman:
  resolving (0–5%)، `Retrieving packages` (5–50%)، الفحوص (50–70%)،
  `(n/m) installing foo` (70–96%)، hooks (96%)، والسقف 98%.

مكافئ apt: `apt-get install -y`, `apt-get remove/purge`, `apt-get dist-upgrade`,
`apt-get install --allow-downgrades`, `apt install ./file.deb`. لا يوجد مكافئ
مباشر لـ `-Syuu`.

---

## 6. محرك libalpm (بدون عملية pacman لكل استعلام)

`crates/tux-libalpm/src/lib.rs` يختار بين:

- `Engine::Direct` ← يستدعي `tux_pacman::queries::*` (أمر pacman).
- `Engine::Libalpm` ← يستدعي `libalpm::*` (مكتبة `alpm` داخل العملية).

رغم ذلك، هذا المحرك لا يزال مرتبطًا بعالم pacman:

| الملف | الاستخدام |
|---|---|
| `libalpm/config.rs:38-43` | قيم افتراضية: `/var/lib/pacman/`, `/var/cache/pacman/pkg/`, `/var/log/pacman.log`, `/etc/pacman.d/gnupg/`, `/usr/share/libalpm/hooks/` |
| `libalpm/config.rs:61` | يقرأ `$TUX_PACMAN_CONF` أو `/etc/pacman.conf` (بما فيه `Include` و`Server` والمعمارية ومسارات الكاش/السجل) |
| `libalpm/mod.rs:30-104` | يفتح `Alpm::new(root, dbpath)`، ويسجّل المستودعات والخوادم من `pacman.conf` |
| `libalpm/mod.rs:110-170` | يحلّل كلمات `SigLevel`، ويضبط مستخدم العزل وملف السجل ومجلد GPG ومجلدات hooks من نفس الملف |
| `libalpm/mod.rs:178-191` | `answer_question()` يقلّد `pacman --noconfirm`: يختار أول مزوّد، ويجيب "لا" على التجاهل |
| `libalpm/transaction.rs:37-50` | يطلق `tux-store <helper-flag> JSON` عبر `pkexec` للتنفيذ كـ root |
| `libalpm/query.rs` | بحث/تفاصيل/مثبّتة/تحديثات/رجع عبر `alpm_*` بدل الأوامر |
| `lib.rs:133` | تثبيت ملف محلي **يعود دائمًا** إلى مسار `pacman -U` عبر pty |

وحدة `libalpm` كلها الآن خلف ميزة Cargo باسم `libalpm` (مفعّلة افتراضيًا لـ Arch). البناءات المحمولة تستخدم `--no-default-features`، فلا تُترجَم هذه الملفات ولا يوجد `NEEDED` لـ `libalpm.so` في أي ملف. واستُبدل استدعاء `alpm::vercmp` في محرك Direct بـ `tux_pacman::vercmp::vercmp`، وهو نقل صرف لخوارزمية pacman (epochs، pkgrel، حروف/أرقام، `~`)، فكاشف الرجع يعمل في البناءين.

---

## 7. كشف المدير والقدرات

- `crates/tux-prime-package-manager/src/lib.rs`: `TUX_BACKEND` يتقدّم على الكشف **فقط إذا كان المدير المسمّى موجودًا فعلًا** (أمر تنفيذي أو قاعدة بيانات). وإلا يُكتب إشعار واحد غير حاجب في السجل ويعمل الكشف التلقائي: `/var/lib/pacman` ثم `pacman` في `$PATH`، بعدها `apt-get` / `dnf` / … والمدير المكتشف بلا مُكيّف يحصل على إشعار قصير «detected — only add-on scripts» في السجل.
- `crates/tux-abi/src/backend.rs:137`: `Capabilities::PACMAN` تعني أن كل
  الميزات متاحة؛ `ADDONS_ONLY` تُستخدم للمديرات المعروفة بلا مُكيّف.
- `crates/tux-script/src/lib.rs:72` و `eval.rs:31`: محرك السكربتات يعيد قراءة
  الملفات بـ `load_all_for(backend.kind)` قبل التشغيل/التقييم.

---

## 8. السكربتات المُرسَلة مع المتجر (`data/scripts/`)

هذه ليست كودًا في `crates/`، لكنها **محتوى يستخدم pacman فعليًا** عند تشغيل
الإضافة، ولذلك هي جزء من صورة النقل إلى apt:

- 440 ملف `*.sh` في المجموع؛ **247** منها تحتوي على `pacman`.
- 36 ملف `*.json` يذكر pacman، أغلبه في `"package_manager": "pacman"` أو في
  الوصف؛ أمر فعلي واحد داخل JSON:
  `data/scripts/peazip-id-1.json:9` → `"shell": "pacman -Si peazip … | awk …"`.

أكثر الأوامر تكرارًا (عدد الأسطر التي ظهرت فيها):

| Command | Count | Usage |
|---|---:|---|
| `pacman -Qq …` | 55 | فحص وجود حزمة قبل التثبيت/الإزالة |
| `pacman -U --noconfirm …` | 37 | تثبيت حزمة `.pkg.tar.zst` ناتجة عن البناء |
| `pacman -Rns --noconfirm …` | 25 | إزالة الحزمة مع التبعيات المعزولة |
| `pacman -Q …` | 19 | قراءة الإصدار/الحالة |
| `pacman -Si …` | 18 | مقارنة الإصدارات وحجم التنزيل |
| `pacman -S --needed …` | 17+ | تثبيت `base-devel`, `curl`, `git`, اعتماديات... |
| `pacman -Sl multilib` | 2 | فحص تفعيل مستودع multilib |
| `pacman -T …` | 1 | فحص اعتماديات غير محققة |
| `pacman -Sp --needed --print-format …` | 1 | حساب حجم التنزيل |
| `pacman -Rdd --noconfirm …` | 1 | إزالة قسرية في سيناريو تضارب |

ملفات pacman أخرى تلمسها السكربتات المُرسَلة:

- **27** سكربتًا يفحص `/var/lib/pacman/db.lck` ويرفض التشغيل أثناء وجود
  معاملة pacman أخرى (مثل `data/scripts/nvidia-drivers-id-1/checking-your-system.sh:6`).
- `data/scripts/gaming-setup-id-1/checking-your-system.sh:7` يتحقق من تفعيل
  `[multilib]` في `/etc/pacman.conf`.
- `data/scripts/fast-mirrors-id-1/` ينسخ احتياطيًا ويعيد كتابة
  `/etc/pacman.d/mirrorlist` عبر `reflector` (4 سكربتات).
- **7** سكربتات تستدعي `yay`، مساعد AUR الذي يغلّف pacman.

بصمات التثبيت تحمل أيضًا بيانات pacman: `crates/tux-abi/src/receipt.rs:41`
يحفظ الحزم التي ثبّتها السكربت، و `Script::record.packages` يكتبها لتدفّق
الإزالة.

كل هذه السكربتات موسومة الآن بـ `"package_manager": "pacman"`، عدا
`hello-test-id-2` و `winrar-wine-id-1` الموسومين `"any"`. نقلها إلى apt يعني
كتابة نسخ `apt`/`dpkg` منها أو إضافة آلية لاختيار الأمر حسب المدير داخل السكربت.

---

## 9. التغليف والبناء

| الملف | الاستخدام |
|---|---|
| `packaging/PKGBUILD:9` | `depends=('pacman' 'curl' 'polkit' 'util-linux' …)` |
| `packaging/PKGBUILD:14` | `optdepends=('pacman-contrib: checkupdates…')` |
| `packaging/tux-store.desktop:9` | `Keywords=pacman;packages;software;store;arch;` |
| `.github/workflows/release.yml:33` | `pacman -Syu --noconfirm --needed …` لتجهيز بيئة الإصدار |

---

## 10. ما **لا** يستخدم pacman (حدود مهمة عند الإضافة)

- `crates/tux-ui/*`: لا **يشغّل** pacman إطلاقًا؛ يقرأ فقط `Backend`/`Capabilities`
  ويرسل رسائل على الناقل (`tux-ui/src/lib.rs:3`). الاستثناء الوحيد قراءة إعداد
  للقراءة فقط: `links.rs:22` يحلّل `/etc/pacman.conf` لاستخراج `Server` الخاص
  بالمستودع، و `state.rs:907` يضع عنوان "from pacman.conf" لرف المستودعات.
- `crates/tux-thumbnail/*`: لا يسأل pacman؛ الأيقونات من الملفات والثيم والكاش.
- `crates/tux-script/*`: لا ينفّذ pacman بنفسه؛ ينفّذ أوامر السكربتات عبر
  `pkexec script` (`src/runner.rs:140`).
- `crates/tux-taxonomy/*`: يستخدم pacman فقط في قسمي Categories / Groups؛ لا
  علاقة له بمنطق التثبيت.

---

## 11. الحزم الوصفية (Meta Packages) مقابل مجموعات الحزم (Groups)

يعرض Tux Store عناصر مثل **Base Devel** (`base-devel`، المستودع `core`،
الإصدار `1-2`) تبدو كأنها "حزمة واحدة تحتوي gcc وmake وغيرهما". خلف مثل هذه
العناصر في pacman آليتان مختلفتان، والكود يتعامل مع كل واحدة بطريقة مختلفة،
لذلك يهم هذا الفرق عند النقل إلى apt/dnf.

### 11.1 الفرق

| | حزمة وصفية (Meta package) | مجموعة (Group) |
|---|---|---|
| هل هي حزمة حقيقية؟ | نعم: لها اسم وإصدار (`1-2`) | لا: مجرد وسم |
| هل تظهر في `pacman -Q`؟ | نعم | لا |
| هل لها إصدار؟ | نعم | لا |
| كيف تسحب بقية الحزم؟ | عبر `depends` الخاص بها | عبر حقل `groups` في **كل عضو** |
| أمثلة | `base`, `base-devel`, `plasma-meta`, `kde-applications-meta` | `gnome`, `gnome-extra`, `xorg`, `plasma`, `kde-applications`, `pro-audio` |

كانت `base-devel` مجموعة سابقًا وصارت الآن حزمة وصفية، لذلك فالمقالات
القديمة التي تسمّيها مجموعة تصف الوضع القديم. وكقاعدة تقريبية: الأسماء التي
تنتهي بـ `-meta` تكون في الغالب حزمًا وصفية.

### 11.2 كيف يعرف pacman ما بداخلها

**الحزمة الوصفية.** الحزمة نفسها فارغة (أو شبه فارغة)، وكل ما تفعله أنها
تعلن اعتماديات. القائمة أدناه مبسّطة؛ والقائمة الحقيقية تأتي من
`pacman -Si base-devel`.

```bash
# PKGBUILD مبسّط
pkgname=base-devel
pkgver=1
pkgrel=2
pkgdesc='Basic tools to build Arch Linux packages'
arch=('any')
depends=(autoconf automake binutils bison debugedit fakeroot flex gawk gcc
         gettext grep groff gzip libtool m4 make patch pkgconf sed sudo
         texinfo which)
# لا توجد خطوة package() تثبّت ملفات
```

عند البناء تتحول `depends` إلى أسطر `depend = gcc` داخل `.PKGINFO` للحزمة،
وفي قاعدة المستودع (`core.db`) تصبح كتلة `%DEPENDS%` في ملف `desc` الخاص بها.
لذلك فإن `pacman -S base-devel` مجرد حلّ اعتماديات عادي: لا يوجد منطق خاص
بالحزم الوصفية.

**المجموعة.** لا وجود مستقلًّا للمجموعة؛ كل عضو يعلن بنفسه أنه ينتمي إليها:

```bash
# في PKGBUILD الخاص بكل عضو
groups=('gnome')
```

يتحول هذا إلى `group = gnome` في `.PKGINFO`، وإلى كتلة `%GROUPS%` فيها `gnome`
في ملف `desc` للعضو داخل قاعدة المستودع. فعند تنفيذ `pacman -S gnome` يمسح
pacman القواعد ويجمع **كل حزمة تحتوي `%GROUPS%` فيها `gnome`**، ثم يسأل أيها
يثبّت (الافتراضي: الكل).

### 11.3 كيف تفحص كل نوع

```bash
# حزمة وصفية
pacman -Si base-devel      # "Depends On" من قاعدة المستودع
pacman -Qi base-devel      # نفس الشيء إذا كانت مثبّتة
pactree -d1 base-devel     # المستوى الأول من الشجرة (pacman-contrib)
pacman -Ql base-devel      # الملفات: غالبًا لا شيء / شبه لا شيء

# مجموعة
pacman -Sg                 # كل المجموعات في قواعد المستودعات
pacman -Sg gnome           # أعضاء مجموعة معيّنة
pacman -Qg gnome           # الأعضاء المثبّتون من مجموعة معيّنة
pacman -Qg                 # كل المجموعات بين الحزم المثبّتة

# هل NAME حزمة أم مجموعة؟
pacman -Si NAME            # ينجح  → حزمة (ربما وصفية)
pacman -Sg NAME            # يعرض أعضاء → مجموعة
```

لعرض الحزم المثبّتة التي لا تملك أي ملفات (وهي غالبًا حزم وصفية):

```bash
for p in $(pacman -Qq); do
  [ -z "$(pacman -Qlq "$p" 2>/dev/null)" ] && echo "$p"
done
```

### 11.4 سلوك الإزالة

- **الحزمة الوصفية:** `pacman -R base-devel` يزيل الحزمة الوصفية فقط؛ وتبقى
  اعتمادياتها وتصير يتيمة (orphans) إن لم يحتجها شيء آخر.
  أمّا `pacman -Rns base-devel` فيزيل أيضًا الاعتماديات التي ثُبّتت بوصفها
  اعتماديات ولا يحتاجها شيء آخر، وما ثُبّت صراحةً يبقى. لإزالة اليتامى
  المتبقية: `pacman -Qdtq | sudo pacman -Rns -`.
- **المجموعة:** لا توجد مجموعة تُحذف. `pacman -R <group>` يزيل كل الأعضاء
  المثبّتين من تلك المجموعة.

### 11.5 ماذا يعني هذا لـ Tux Store

- الحزمة الوصفية **لا تحتاج كودًا خاصًا**. تمرّ بنفس مسارات أي حزمة: `-Si` /
  `-Sl` (القسم 2)، وخطة التثبيت من `-Sp` (التي تسرد اعتمادياتها)، و`Install` /
  `Remove` (القسم 5). ومن أنماط الإزالة في 5.1، نمط **Complete** (`-Rns`) هو
  الذي يزيل أيضًا أدوات البناء التي تقف خلف `base-devel`.
- لا تظهر المجموعة إلا عبر `pacman -Sgg` و `pacman -Qg`
  (`taxonomy.rs:282-283`، القسم 3)، أي في قسم Groups، ولا تظهر في `-Si` /
  `-Sl`. وتمرير اسم مجموعة إلى `Operation::Install` ينفّذ
  `pacman -S --noconfirm -- <group>`، فيثبّت الاختيار الافتراضي (كل الأعضاء).
- السكربتات المُرسَلة تثبّت `base-devel` بـ `pacman -S --needed` (القسم 8)،
  وهذا يعتمد على سلوك الحزمة الوصفية أعلاه.

ملاحظات نقل إلى apt/dnf:

- الحزم الوصفية في Debian هي أيضًا حزم عادية (مثل `build-essential` التي تعتمد
  على `gcc` و`g++` و`make` و`dpkg-dev` و`libc6-dev`)، فلا تحتاج شيئًا خاصًا في
  مُكيّف apt.
- apt لا يملك مجموعات حزم؛ أقرب شيء إليها مهام tasksel، وهي بدورها حزم وصفية.
  أمّا dnf فلديه مجموعات (`dnf group list` و`dnf group info` و
  `dnf group install`)، لذلك يحتاج مُكيّف dnf إلى مقابل خاص بـ `-Sgg` / `-Qg`.

---

## 12. خلاصة: ما الذي يحتاج مُكيّف apt؟

| # | السطح | الملف | المطلوب |
|---:|---|---|---|
| 1 | تشغيل الأوامر | `tux-pacman/src/runner.rs` | مشغّل `apt`/`dpkg` بنفس واجهة `Captured` |
| 2 | الاستعلامات | `queries.rs` | `-Si`, `-Ss`, `-Sp`, `-Qip`, `-Sl`, `-Qu` |
| 3 | التصنيف | `taxonomy.rs` | `pacman-conf`, `-Sgg`, `-Qg`, mirrorlist |
| 4 | المثبّتة محليًا | `localdb.rs` | `/var/lib/dpkg/status` |
| 5 | تقدّم التثبيت | `progress.rs` | تحليل إخراج `apt-get` (مختلف تمامًا) |
| 6 | العمليات | `tux-libalpm/src/direct.rs` | خريطة `Operation` → أوامر apt + pty |
| 7 | محرك libalpm | `tux-libalpm/src/libalpm/*` | مُكيّف apt في بوابة `Engine` أو محرك ثالث |
| 8 | كشف المدير | `tux-prime-package-manager/src/lib.rs` | أضف apt كمدير مدعوم بدل `ADDONS_ONLY` |
| 9 | السكربتات | `data/scripts/*.sh` | نسخ apt/dpkg أو اختيار داخلي حسب `package_manager` |
| 10 | التغليف | `PKGBUILD`, workflow | حزمة `.deb`/مستودع مناسب + dependencies |
| 11 | الواجهة | `tux-ui/src/state.rs` | لا تغيير تقريبًا: كل شيء يمرّ عبر `Backend` + الرسائل |
| 12 | روابط الويب | `tux-ui/src/links.rs:22` | اقرأ مصادر المدير الجديد (`sources.list.d`) بدل `pacman.conf` |

> القاعدة الذهبية المستفادة من الكود الحالي: كل ما يعرف pacman محصور في
> `tux-pacman` + `tux-libalpm` + `tux-prime-package-manager`. الواجهة ومحرك
> السكربتات لا يعرفان شيئًا عن أوامر مدير الحزم، لذلك إضافة apt هي عمل مُكيّف
> جديد في تلك الطبقة، بلا أي تغيير في الواجهة.