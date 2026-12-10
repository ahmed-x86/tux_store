# دعم apt (Debian وUbuntu وMint وPop!_OS)

> النسخة الإنجليزية: [DOCS/APT_SYSTEM.md](../DOCS/APT_SYSTEM.md).
> المراجعة الكاملة للأوامر والبيانات: [all_apt_command_used.md](all_apt_command_used.md).

يتعامل Tux Store مع apt/dpkg بوصفه خلفية كاملة إلى جانب pacman/libalpm وdnf/rpm. ولا
يوجد أي شيء خاص بـ apt مُثبّت داخل الواجهة: تكتشف `tux-prime-package-manager`
مدير apt على الجهاز وتوجّه جميع استدعاءات `PackageEngine` إلى حزمة `crates/tux-apt` الواحدة.

## ما يعمل

- البحث وتفاصيل الحزمة (خطة الاعتماديات والأحجام) عبر `apt-cache` و
  `apt-get -s install`.
- التثبيت والإزالة (بأنماطها الخمسة) وترقية النظام عبر `apt-get` / `dpkg`
  (ضمن `script` عند توفّره أو مباشرةً عبر `pkexec env ...`)، مع شريط تقدّم حيّ.
- قائمة التحديثات (`apt-get -s upgrade`) وقائمة المثبّتة (تُقرأ مباشرة من
  `/var/lib/dpkg/status`).
- المستودعات، المقروءة من `/etc/apt/sources.list` و `/etc/apt/sources.list.d/`
  مع قوائم الحزم من `/var/lib/apt/lists/*_Packages`.
- **الفئات (Categories)** من كتالوجات AppStream المدمجة مع `apt-cache pkgnames` والحزم المثبّتة.
- **المجموعات (Groups)** من حقل `Section:` الخاص بـ APT (`/var/lib/apt/lists/*_Packages` + `/var/lib/dpkg/status`).
- سكربتات الإضافات التي يكون `package_manager` لها `apt` أو `any`.
- تُكتشف الحزم الوصفية من بياناتها نفسها: `Section: metapackages`، أو حزمة
  صغيرة جدًا (`Installed-Size <= 8 KiB`) مع تبعيات — بلا قائمة أسماء.
- تعرض Settings > Package Engine خيار `APT` فقط، دون إظهار أزرار `Direct pacman` أو فلاتر AUR.

## ما لا يعمل بعد

- **تخفيض الإصدار** — لا يوجد بعد كاشف مثبّت-مقابل-Candidate؛ ميزة `downgrade`
  مطفأة في `Capabilities::APT`.
- **zypper / nix** — معروفة، لكنها لا تزال بوضع الإضافات فقط. أمّا dnf فلها مُكيّف خاص بها؛ راجع [DNF_SYSTEM.md](DNF_SYSTEM.md).

## الحزمة التي تقوم بالعمل

يعيش كل منطق apt/dpkg داخل الحزمة القانونية الواحدة `crates/tux-apt/`
(`AptEngine` المنفّذة لـ `PackageEngine`)، والموجّهة عبر `tux-prime-package-manager`.
لا توجد حزمة منفصلة باسم `tux-apt-module` أو `libtux_apt.so`.

## `TUX_BACKEND=apt`

يُقبل التجاوز فقط إذا كان apt موجودًا فعلًا (`apt-get` / `apt` في `$PATH`، أو
وجود `/var/lib/dpkg/status`)؛ وإلا يُسجّل إشعار واحد غير حاجب ويعمل الكشف
التلقائي. وبدون تجاوز، يفحص الكشف pacman أولًا، ثم apt، ثم dnf / zypper / nix.

## البيانات الخاصة بكل خلفية

الحقل `package_manager` (`pacman` / `apt` / `dnf` / `any`) مشترك بين كل ملفات
البيانات، لا السكربتات وحدها؛ وغياب الحقل يعني `pacman` كما كان. والملفات التي
تحتاج محتوى مختلفًا تعيش في مجلد `data/apt/` الخاص بالخلفية تختاره
`crates/tux-abi/src/paths.rs::for_backend`:

- `data/apt/categories.json` و `data/apt/hidden_packages.json` و
  `data/apt/group-families.json`؛
- `data/apt/images/remote_images.json` و
  `data/apt/images/icons/custom_icons.json`؛
- بيانات لقطات الشاشة، مثل
  `"packages": {"pacman": "kdenlive", "apt": null}` (`null` = لا يوجد اسم apt
  بعد)؛
- فئات الإضافات والحزم ذات الحالات الخاصة، التي تحمل `package_manager`.

أي اسم مختار لا يستطيع apt حلّه يصبح نموذجًا موسومًا `external` بدل أن يكسر الرف
(ولا يُوسَم أبدًا بـ `aur`). راجع [PACKAGE_MODEL.md](PACKAGE_MODEL.md) للنوع المشترك.
