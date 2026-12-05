# دعم apt (Debian وUbuntu وMint وPop!_OS)

> النسخة الإنجليزية: [DOCS/APT_SYSTEM.md](../DOCS/APT_SYSTEM.md).
> المراجعة الكاملة للأوامر والبيانات: [all_apt_command_used.md](all_apt_command_used.md).

يتعامل Tux Store مع apt/dpkg بوصفه خلفية كاملة إلى جانب pacman/libalpm. ولا
يوجد أي شيء خاص بـ apt مُثبّت داخل الواجهة: يقرأ المتجر `Backend` و
`Capabilities` ثم يوجّه الطلب إلى مُكيّف `tux-apt`.

## ما يعمل

- البحث وتفاصيل الحزمة (خطة الاعتماديات والأحجام) عبر `apt-cache` و
  `apt-get -s install`.
- التثبيت والإزالة (بأنماطها الخمسة) وترقية النظام عبر `apt-get` / `dpkg` على
  pty، مع شريط تقدّم حيّ، باستخدام `pkexec` عند عدم وجود صلاحيات root.
- قائمة التحديثات (`apt-get -s upgrade`) وقائمة المثبّتة (تُقرأ مباشرة من
  `/var/lib/dpkg/status`).
- المستودعات، المقروءة من `/etc/apt/sources.list` و `/etc/apt/sources.list.d/`،
  وفئات AppStream.
- سكربتات الإضافات التي يكون `package_manager` لها `apt` أو `any`.
- تُكتشف الحزم الوصفية من بياناتها نفسها: `Section: metapackages`، أو حزمة
  صغيرة جدًا (`Installed-Size <= 8 KiB`) مع تبعيات — بلا قائمة أسماء.

## ما لا يعمل بعد

- **المجموعات (Groups)** — apt لا يملك مجموعات حزم؛ لذا يُخفى قسم Groups.
- **تخفيض الإصدار** — لا يوجد بعد كاشف مثبّت-مقابل-Candidate؛ ميزة `downgrade`
  مطفأة في `Capabilities::APT`.
- **zypper / nix** — معروفة، لكنها لا تزال بوضع الإضافات فقط. أمّا dnf فلها مُكيّف خاص بها؛ راجع [DNF_SYSTEM.md](DNF_SYSTEM.md).
- **نسخ سكربتات apt** — `data/scripts/` لا يزال pacman/`any`؛ وتظهر على apt
  سكربتات `any` فقط. ومسارات إيصالات apt غير منجزة بعد.

## أي مكتبة تقوم بالعمل

`libtux_apt.so` وحدة ناقل **اختيارية** تُصدّرها الحزمة
`crates/tux-apt-module` (باسم الوحدة `"apt"`). وتُعلن فقط أن مُكيّف apt مثبّت.
أمّا الاستعلامات والمعاملات الفعلية فتجري في مكتبة `tux-apt` rlib المرتبطة بـ
`libtux_search.so` و `libtux_install.so`؛ والمضيف يحمّل كل `libtux_*.so` عند
الإمكان، لذا يمكن لتثبيت pacman فقط أن يحذف `libtux_apt.so`.

## `TUX_BACKEND=apt`

يُقبل التجاوز فقط إذا كان apt موجودًا فعلًا (`apt-get` / `apt` في `$PATH`، أو
وجود `/var/lib/dpkg/status`)؛ وإلا يُعرض إشعار واحد غير حاجب ويعمل الكشف
التلقائي. وبدون تجاوز، يفحص الكشف pacman أولًا، ثم apt، ثم dnf / zypper / nix.
وعلى apt يعرض سطر «وحدات الخلفية» الملفات `libtux_apt.so` و
`libtux_search.so` و `libtux_install.so` كاختيارية عند التحميل.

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

أي اسم مختار لا يستطيع apt حلّه يصبح نموذجًا موسومًا `aur` بدل أن يكسر الرف.
راجع [PACKAGE_MODEL.md](PACKAGE_MODEL.md) للنوع المشترك.
