> ترجمة عربية لملف [DOCS/PACMAN_MANAGER.md](../DOCS/PACMAN_MANAGER.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# طبقة Pacman (`tux-pacman` + `tux-search`)

الملفات: `crates/tux-pacman/src/{runner,info,localdb,queries}.rs`، `crates/tux-search/src/{lib,catalog,normalize}.rs`

`tux-pacman` مكتبة عادية (بلا ناقل رسائل وبلا FFI) حتى يمكن اختبارها كوحدات؛ أمّا `tux-search` فهي الوحدة التي تحوّل طلبات الناقل إلى استدعاءات لها. كل ما هنا **للقراءة فقط**: إنها تطرح الأسئلة على pacman فحسب.

## طبقة الخلفية

تحتوي `tux-abi::backend` على الأنواع `Backend` و`BackendKind` و`Capabilities` و`Feature` بوصفها بيانات فقط؛ وتكتشف `tux-prime-package-manager` المدير النشط (`TUX_BACKEND` يتجاوزها، وإلا فتُفحص `/var/lib/pacman`/`pacman` و`apt` و`dnf` و`zypper` و`nix` بهذا الترتيب عبر `is_available_on_this_system()` لكل خلفية). تقرأ الواجهة `Backend` و`Capabilities` و`BackendUiMeta` ولا تشغّل pacman أبدًا. تتحقق `tux-search` و`tux-install` و`tux-thumbnail` من الخلفية النشطة قبل الإجابة، وتردّ بـ `Message::Unsupported{backend, feature}` عندما لا يكون الطلب مدعومًا. يعرض pacman و libalpm مجموعة القدرات كاملة؛ **وأصبح apt خلفية حقيقية أيضًا**: فـ `Capabilities::APT` يدعم search و details و install و remove و updates و system_upgrade و installed_list و taxonomy_repositories و taxonomy_groups (أقسام APT) و categories و addons، مع إيقاف التخفيض (راجع [APT_SYSTEM.md](APT_SYSTEM.md)). **وأيضًا أصبح dnf خلفية حقيقية**: فـ `Capabilities::DNF` تدعم السطح الكامل من ضمنه مجموعات comps والتخفيض (راجع [DNF_SYSTEM.md](DNF_SYSTEM.md)). أمّا zypper و nix فمعروفان لكنهما بلا مُكيّف حزم: يعرضان `Feature::Addons` فقط، لذا يُظهر المتجر إضافات السكربتات المستقلة بلا نتائج حزم (راجع [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md#package-managers) للحقل `package_manager` الذي يقرر أي سكربتات تظهر). يبقى كل كود pacman/libalpm في `tux-pacman`/`tux-libalpm`؛ وكل كود apt في `tux-apt`؛ وكل كود dnf في `tux-dnf`؛ وتوجّه `tux-prime-package-manager` استدعاءات `PackageEngine` دون تسريب أي تفاصيل خاصة بالخلفية إلى الواجهة.

يُتحقق من `TUX_BACKEND`: إذا كان التجاوز يسمّي مديرًا لا أمرًا تنفيذيًا ولا قاعدة بيانات له، يُرفض مع `Message::Notice` واحد غير حاجب يُكتب في السجل، ويعمل الكشف التلقائي (مثال: `TUX_BACKEND=pacman` على Ubuntu → «pacman is not available on this machine; detecting automatically»). والمدير المكتشف بلا مُكيّف يسجّل إشعارًا قصيرًا آخر ويعمل بوضع الإضافات فقط.

تبعية `alpm` خلف ميزة Cargo باسم `libalpm` (مفعّلة افتراضيًا لـ Arch، ومطفأة مع `cargo build --no-default-features`). بدونها يكون Direct هو المحرك الوحيد ولا يربط أي ملف `libalpm.so`. ويستخدم كاشف الرجع في Direct الدالة `tux_pacman::vercmp`، وهي نقل صرف بلغة Rust لمقارنة إصدارات pacman، فتعمل بدون libalpm أيضًا. راجع [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md).

## `runner.rs`

`run(program, args, timeout) -> Captured { stdout, stderr, code, timed_out }`

- يفرض `LC_ALL=C` بحيث تكون المخرجات دائماً بالإنجليزية وقابلة للتحليل.
- تُفرَّغ stdout و stderr على خيوط منفصلة، فلا يمكن لعملية كثيرة الكلام أن تُجمّد نفسها بسبب أنبوب ممتلئ.
- تُستطلع العملية الفرعية بنوم تكيّفي (1 ms يتضاعف إلى 20 ms) وتُقتل **عند انتهاء المهلة**.
- `in_path(name)` يتحقق من `$PATH` بحثاً عن ملف تنفيذي.

## `localdb.rs` — قاعدة البيانات المحلية، تُقرأ مباشرة

`/var/lib/pacman/local/<name>-<version>-<release>/desc` (يُتجاوز بـ `TUX_PACMAN_DBPATH`).

- `installed_names()` هي استدعاء `readdir` واحد؛ واسم الحزمة هو كل ما قبل الشرطتين الأخيرتين في اسم المجلد.
- `read_all()` / `read_one()` تحلّل `desc` بحثاً عن `%VERSION%` و`%DESC%` و`%SIZE%` و`%REASON%` (`1` = مثبّتة كتبعية، وغيابها = مثبّتة صراحةً).

وهذا يُلغي استدعاءات `pacman -Q` تماماً: فقاعدة البيانات المحلية تُقرأ مباشرةً بلغة Rust.

## `info.rs`

`parse_info()` تقسّم مخرجات `pacman -Si/-Qi` إلى خريطة `key → value` واحدة لكل حزمة. وتُجمع أسطر التكملة ذات الإزاحة بمسافة. وتُعيد `parse_size("12.34 MiB")` بايتات (`B`, `KiB`, `MiB`, `GiB`, `TiB`).

## `queries.rs`

| الدالة | استدعاءات pacman | ملاحظات |
|---|---|---|
| `packages_by_name(names)` | استدعاء `-Si -- …` واحد | نتيجة واحدة لكل اسم مطلوب بالترتيب؛ والأسماء المجهولة تصبح نموذجاً بديلاً `aur` (أو البيانات المحلية إذا كانت مثبّتة) |
| `exact(name)` | عبر ما سبق | |
| `search(query, limit)` | استدعاء `-Ss -- <words>` واحد | راجع أدناه |
| `details(name)` | `-Sp --print-format "%n\|%s"`، ثم `-Si` واحد للحزم المخطّطة | راجع أدناه |
| `installed_packages()` | `-Sl` واحد (وسوم المستودعات) + قاعدة البيانات المحلية | الحزم المثبّتة صراحةً فقط، مرتّبة |
| `updates()` | `checkupdates`، أو `pacman -Qu` عند غياب pacman-contrib | |
| `sync_versions()` | `-Sl` واحد | `name → (repo, version)`، والمستودع الأول يفوز؛ ويغذّي كشف التخفيض |

المهولات: المعلومات 10 ثوانٍ، الخطة 20 ثانية، البحث 8 ثوانٍ، `-Sl` 15 ثانية، `checkupdates` 60 ثانية.

### البحث

- كل كلمة تُهرَّب لمحرك التعابير النمطية POSIX الخاص بـ pacman (فيُعالَج اسم حزمة مثل `c++` بشكل صحيح)، و `--` يمنع قراءة استعلام مثل `-x` كخيار.
- لا تُحتفظ بنتيجة إلا إذا كان **الاسم المُوحَّد** (أشكال الحروف العربية موحّدة، بحروف صغيرة، وبلا مسافات أو `-` أو `_` أو `.`) يحتوي على الاستعلام المُوحَّد — وهي القاعدة نفسها المستخدمة في بحث سكربتات الإضافة.
- بالنسبة لاستعلام يحتوي على العربية، تُقبل أيضاً مطابقة **الوصف** بعد التوحيد (`pacman -Ss` يبحث في الأوصاف بالفعل؛ وكان المحلّل يحتفظ بالأسماء فقط سابقاً).
- تُزال النتائج المكرَّرة وتُرتَّب: المطابقة التامة أولاً، ثم مطابقة البادئة، ثم الأسماء الأقصر أولاً. والحد الأقصى **200** (وأُزيل حد سابق قدره 60 *قبل* الترتيب)؛ وتقسّم الواجهة النتائج إلى صفحات.
- تأتي راية `installed` من قاعدة البيانات المحلية، لا من `[installed]` في المخرجات.

توحيد الحروف العربية مشترك مع محرك libalpm وكتالوج الإضافات. راجع [ARABIC_SEARCH.md](ARABIC_SEARCH.md) للخريطة ومفتاح البحث وقواعد الاحتياط المطابقة تماماً.

### التفاصيل

1. `pacman -Sp --print-format "%n|%s" -- <pkg>` يشغّل حلّال التبعيات الحقيقي في pacman ويعيد الخطة (الأسماء + أحجام التنزيل).
2. إذا كانت الخطة فارغة (حزمة غريبة/AUR) تعود التفاصيل إلى الحجم المسجّل في قاعدة البيانات المحلية ويصبح `plan_ok = false`.
3. استدعاء `pacman -Si -- <all planned>` واحد يوفّر حجم التثبيت لكل حزمة مخطّطة.
4. لكل حزمة مخطّطة: أضفها إلى `total_installed`؛ وإذا لم تكن **مثبّتة** فأضفها أيضاً إلى `total_download` و`net_upgrade`؛ وتصبح الحزمة المستهدفة نفسها `app_size`؛ وتصبح الحزم الأخرى تبعيات تُقسَم إلى `installed_deps` / `new_deps`.
5. تُرتَّب التبعيات بالمثبّتة أولاً (ترتيب مستقر).

أي عمليتان بدلاً من أربع (`-Si`, `-Sp`, `-Q`, `-Si`).

**الحزم الوصفية (Meta packages).** أي حزمة `Installed Size = 0` و`Depends On`
مباشر غير فارغ هي حزمة تعتمد على غيرها فقط (`base-devel`، `base`،
`plasma-meta`…)؛ لاحقة `-meta` مجرد إشارة مساعدة وليست شرطًا. القاعدة مطبّقة
مرة واحدة في `tux-pacman::info` (`is_meta` / `is_meta_from_parts`)، و`direct_dep_names`
يزيل قيود الإصدار مثل `glibc>=2.27`. كلا المحركين يستدعيانها، فيعطيان نفس
النتيجة في Direct وLibalpm. للحزمة الوصفية تُحلّ الخطة من أعضائها في **استدعاء
`-Sp` دفعة واحدة** (أو معاملة libalpm واحدة): الحزمة الوصفية المثبّتة تستخدم
`%DEPENDS%` من قاعدة البيانات المحلية للكشف، ثم `-Si -- <members>` دفعة واحدة
لصفوف الأعضاء. صفحات الحزم العادية لا تدفع أي ثمن من هذا.
راجع `DOCS_AR/all_pacman_command_used.md#11-الحزم-الوصفية-meta-packages-مقابل-مجموعات-الحزم-groups`.

### التحديثات

`checkupdates` (من `pacman-contrib`) يُزامن نسخة خاصة من قواعد البيانات دون صلاحيات الجذر ولا يمكن أن يسبب ترقية جزئية، لذا يُفضَّل. ورمز خروجه 2 يعني "لا توجد تحديثات". أما البديل `pacman -Qu` فيُبلغ فقط عمّا تعرفه آخر مزامنة بالفعل (الخروج 1 = لا شيء).

## `tux-search` (الوحدة)

- **الكتالوج** — راجع [ADDONS_SYSTEM.md](ADDONS_SYSTEM.md) و[Home_Page_Categorization.md](Home_Page_Categorization.md).
- **خيط واحد لكل طلب.** تحمل عمليات البحث رقم جيل: إذا بدأ بحث أحدث، فلا ينشر البحث الأقدم نتائجه.
- **ذاكرة الصفحة الرئيسية** — تُبنى مرة واحدة باستدعاء `-Si` واحد للقائمة المختارة كاملة؛ والطلبات اللاحقة تُحدّث رايات التثبيت فقط.
- **ذاكرة التفاصيل** — حتى 32 إدخالاً، ومدة صلاحية 60 ثانية.
- **فحص التخفيض** — ينفّذ `DowngradeCheckRequested` الدالة `tux_libalpm::downgrades()` على عامل ويجيب بـ `DowngradeCheckReady{packages, error}`. راجع [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).
- تُلقى الذاكرتان عند سماع `OperationFinished`.
