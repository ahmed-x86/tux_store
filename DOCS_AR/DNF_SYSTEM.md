> ترجمة عربية لملف [DOCS/DNF_SYSTEM.md](../DOCS/DNF_SYSTEM.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# دعم dnf (Fedora وRHEL وCentOS Stream وRocky وAlmaLinux)

> **ملاحظة: هذا الدعم أولي (beta) — ناقس وغير مستقر بعد.** ما لا يعمل بعد هو
> مذكور في قسم «ما لا يعمل بعد» أدناه، ولا يُنصح به على أجهزة مهمة حتى ينضج.

يعامل Tux Store dnf/rpm كخلفية كاملة إلى جانب pacman/libalpm وapt/dpkg. ولا
يوجد أي شيء خاص بـ dnf مُثبّت داخل الواجهة: يقرأ المتجر `Backend` و
`Capabilities` ثم يوجّه الطلب إلى مُكيّف `tux-dnf`.

## ما يعمل

- البحث وتفاصيل الحزمة (خطة الاعتماديات والأحجام) عبر `dnf search` و
  `dnf repoquery` و`dnf install --assumeno`.
- التثبيت والإزالة (بأنماطها الخمسة) وترقية النظام (`dnf upgrade --refresh`)
  وتخفيض النظام (`dnf distro-sync`) على pty، مع شريط تقدّم حيّ، باستخدام
  `pkexec` عند عدم وجود صلاحيات root.
- قائمة التحديثات (`dnf check-update`) وقائمة المثبّتة (`dnf repoquery
  --userinstalled` مدموجًا مع `rpm -qa`).
- المستودعات، المقروءة من `/etc/yum.repos.d/*.repo`، وفئات AppStream.
- **المجموعات (Groups)** من بيانات comps الخاصة بـ dnf (`dnf group list
  --ids` + `dnf group info`)، مدموجة في عائلات عبر `data/dnf/group-families.json`.
- **تخفيض الإصدار**: الحزم المثبّتة التي نسختها المحلية أحدث من نسخة المستودع
  المفعّل (`dnf repoquery` + `rpmvercmp` يفهم epoch/tilde/caret، منقولة
  بلغة Rust خالصة). `downgrade` مفعّلة في `Capabilities::DNF`.
- سكربتات الإضافات التي يكون `package_manager` لها `dnf` أو `any`.
- تُكتشف الحزم الوصفية من بيانات rpm نفسها، لا من قائمة أسماء: حزمة
  تبعياتها حقيقية و`%{SIZE}` لها 8 KiB أو أقل، أو أنها عضو في مجموعة comps.
  انظر `is_meta_from_dnf_parts`.
- ملفات الحزمة المحلية: `tux-store openpkgfile foo.rpm` يقرأ الرأس بـ
  `rpm -qp` ويثبّتها بـ `dnf install`. مسار الاستعلام يعمل، لكن قائمة السماح
  لفتح الملفات في الواجهة ما زالت pacman فقط، لذا فتح `.rpm` من مدير الملفات
  غير موصول بعد (نفس القيد الذي يواجهه مسار `.deb` في apt).

## ما لا يعمل بعد

- **لا قراءة مجانية لقائمة المثبّت.** على عكس ملف `status` الخاص بـ dpkg أو
  قاعدة بيانات pacman المحلية، لا يوجد في عالم rpm ملف مسطّح يقرأه المتجر.
  كل تحديث لقائمة المثبّت يولّد عملية `rpm -qa` كاملة، والجزء الممثّل
  صراحةً يولّد أيضًا `dnf repoquery --userinstalled`.
- **استعلامات بداية باردة أبطأ.** يحمّل dnf بيانات المستودعات ويفحصها في
  عدة استدعاءات؛ `dnf check-update` البارد أو أوّل `dnf repoquery` قد يستهل
  عدة ثوانٍ. يستخدم المُكيّف مواعيد انتهاء أطول من pacman/apt، لكن فتح الصفحة
  الأولى ما زال بطيئًا بشكل ملحوظ.
- **تخفيض الإصدار يعتمد على أن نسخة أقدم ما زالت متاحة.** `dnf downgrade`
  يمكنها اختيار نسخة لا تزال موجودة في مستودع فعّال أو كاش أو
  archive/vault repo. الكاشف يعرّف المرشحين؛ لا يمكنه أن يجعل RPM قديمًا
  غير متاح يظهر من جديد.
- **الإزالة القسرية تعود إلى rpm الخالص.** لا يوجد في dnf مفتاح دقيق
  «تجاهل التبعيات». `RemoveMode::Force` يحاول `dnf remove --skip-broken`
  ثم `rpm -e --nodeps`، الذي يمحو الحزمة حتى إن كانت الحزم المثبّتة
  المعتمدة عليها ما زالت تحتاجها. تحذِي واجهة المستخدم هي الحماية الوحيدة.
- **بيانات dnf خاصة هي موضع مؤقت.** `data/dnf/` تشغّل مجموعة صغيرة من أسماء
  حزم Fedora، وقائمة إخفاء فارغة، وتسميات عائلات. الأرفف الرئيسية المنسّقة
  ولقطات الشاشة وفئات الإضافات لا تزال تحتاج عملًا لكل توزيعة.
- **سكربتات الإضافات** ما زالت في الشجرة المشتركة `data/scripts/`؛ وتظهر
  فقط السكربتات المعلّمة `dnf` أو `any`. نسخ سكربتات dnf الخاصة ومسارات
  الإيصالات غير منجزة بعد.
- **zypper / nix** — معروفة، لكنها لا تزال بوضع الإضافات فقط.

## أنماط الإزالة

أنماط الواجهة الخمسة تركّب أوامر dnf/rpm؛ والجدول الدقيق في
`.agent/pacman_to_dnf.md` ومنفّذ بـ `transaction::remove_script`:

| النمط | الأمر |
|---|---|
| Basic | `dnf remove -y -- pkg` |
| Reset | إزالة، ثم `rm -f` ملفات `%config` التي عدّدها rpm قبل الإزالة |
| Clean | إزالة، ثم `dnf autoremove -y` |
| Force | `dnf remove -y --skip-broken -- pkg` **أو** `rpm -e --nodeps -- pkg` |
| Complete | إزالة + `dnf autoremove -y` + تنظيف `%config` |

## أي مكتبة تقوم بالعمل

`libtux_dnf.so` وحدة ناقل **اختيارية** تُصدّرها الحزمة
`crates/tux-dnf-module` (باسم الوحدة `"dnf"`). وتُعلن فقط أن مكيّف dnf
مثبّت. أمّا الاستعلامات غير القابلة للكتابة والمعاملات الفعلية فتجري في
مكتبة `tux-dnf` rlib المرتبطة بـ `libtux_search.so` و
`libtux_install.so`؛ والمضيف يحمّل كل `libtux_*.so` عند الإمكان، لذا يمكن
لتثبيت pacman فقط أن يحذف `libtux_dnf.so`.

`tux-dnf` **لا يربط أي مكتبة C**: لا `librpm` ولا `libdnf`. كل شيء أمر
فرعي `dnf` / `rpm` أو قراءة ملف عادية، فالبناء المحمول يبقى بلا `NEEDED`
جديدة. مقارنة الإصدارات منقولة بلغة Rust خالصة من `rpmvercmp`
(`epoch:version-release` و`~` و`^`).

## `TUX_BACKEND=dnf`

يُقبل التجاوز فقط إذا كان dnf موجودًا فعلًا (`dnf` في `$PATH`، أو
`/var/lib/rpm`). وإلا يُعرض إشعار واحد غير حاجب ويعمل الكشف التلقائي.
وبدون تجاوز، يفحص الكشف pacman أولًا، ثم apt، ثم dnf، ثم zypper / nix.
وعلى dnf يعرض سطر «وحدات الخلفية» الملفات `libtux_dnf.so` و
`libtux_search.so` و `libtux_install.so` كاختيارية عند التحميل.

## البيانات الخاصة بكل خلفية

الحقل `package_manager` (`pacman` / `apt` / `dnf` / `any`) مشترك بين كل ملفات
البيانات، لا السكربتات وحدها؛ وغياب الحقل يعني `pacman` كما كان. والملفات التي
تحتاج محتوى مختلفًا تعيش في مجلد الخلفية الخاص بها تحت `data/` يختاره
`crates/tux-abi/src/paths.rs::for_backend`:

- `data/dnf/categories.json` و `data/dnf/hidden_packages.json` و
  `data/dnf/group-families.json`؛
- `data/dnf/images/remote_images.json` و
  `data/dnf/images/icons/custom_icons.json`؛
- بيانات لقطات الشاشة، مثل
  `"packages": {"pacman": "kdenlive", "apt": "kdenlive", "dnf": "kdenlive"}`
  (`null` = لا اسم dnf بعد)؛
- فئات الإضافات والحزم الخاصة، التي تحمل `package_manager`.

الأسماء المنسّقة التي لا يستطيع dnf حلّها تصبح كائن `aur`-label بدل كسر
رفّ. راجع [PACKAGE_MODEL.md](PACKAGE_MODEL.md) للنوع المشترك.
