> ترجمة عربية لملف [DOCS/ENGINE_TRAIT.md](../DOCS/ENGINE_TRAIT.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# طبقة محرك الحزم (`tux-prime-package-manager` و`tux-abi::package_engine`)

الملفات: `crates/tux-prime-package-manager/src/lib.rs`، `crates/tux-abi/src/package_engine.rs`

تُعدّ `tux-prime-package-manager` **الطبقة الوسطى الموحّدة الوحيدة** بين حزم التطبيق والناقل (`tux-ui`، `tux-search`، `tux-install`، `tux-store`، `tux-script`، `tux-thumbnail`) والخلفيات الأربع الملموسة (`tux-pacman`، `tux-libalpm`، `tux-apt`، `tux-dnf`).

تُعرّف السمة `PackageEngine` وأنواعها المشتركة في `tux-abi::package_engine` (لكي تعتمد حزم الخلفيات على `tux-abi` فقط دون اعتماد دائري في Cargo) ويُعاد تصديرها من جذر `tux-prime-package-manager` الذي يتولّى أيضًا كشف المدير النشط وبناء المحرك (`detect()`، `detect_with_notice()`، `detect_engine()`، `detect_engine_with_notice()`، `build_engine()`، `manager_present()`).

## قاعدة الحدود

- **داخل حزمة الخلفية:** إنشاء الأوامر (`pacman`، `apt-get`، `dpkg`، `dnf`، `rpm`)، ورفع الصلاحيات (`pkexec` + مغلّف `script` الاختياري)، وتحليل المخرجات والأخطاء، وقارئات قاعدة البيانات المحلية، ومقارنة الإصدارات (`vercmp` / `rpmvercmp`)، وتحليل سطور `ProgressTracker` — كلها **تفاصيل تنفيذ خاصة** بتلك الخلفية.
- **خارج حزم الخلفيات:** تستدعي `tux-ui` و`tux-search` و`tux-install` و`tux-script` و`tux-thumbnail` واجهة `tux-prime-package-manager` / `PackageEngine` فقط، ولا تتفرّع على `BackendKind` (`if backend == …` / `match backend`) ولا تربط `tux-pacman` / `tux-apt` / `tux-dnf` / `tux-libalpm` مباشرة.
- **بيانات العرض تأتي من المحرك:** خيارات المحرك في الإعدادات (`available_engines()`)، وعنوان الطرفية، ومصادر التصنيف، ورسائل عدم توفّر الخطة، وامتدادات الحزم المحلية (`.pkg.tar.*`، `.rpm`، `.deb`)، وروابط الويب (`package_url()`) تأتي جميعها من `PackageEngine::ui_metadata()` و`PackageEngine::package_url()`.

## الأنواع المشتركة عند الحدود

| النوع | الدور |
|---|---|
| `Weights` | `HashMap<String, u64>` يربط اسم الحزمة بحجمها المثبّت (بايت) القادم من `DetailsReady` |
| `TxEvent` | `Output(String)` أو `Progress(f64)` يُبَثّان من معاملة جارية |
| `TxEmitter` | `Arc<dyn Fn(TxEvent) + Send + Sync>` — مُستقبل أحداث آمن للخيوط |
| `OperationHandle` | يغلّف إمّا `JoinHandle<i32>` الذي تمّ تشغيله (`spawned`) أو رمز خرج فوري (`finished`)، ويعرض `wait(self) -> i32` |
| `LocalPackageInfo` | `{ package, details, reinstall }` تُعيده `local_package` |
| `TaxonomyPackages` | `{ kind, id, title, subtitle, packages }` تُعيده `taxonomy_packages` |
| `EngineOption` | `{ id, label, description, family }` القابلة للاختيار في Settings > Package Engine حسب التوزيعة المكتشفة؛ و`family` هي صيغة الحزمة (`arch` / `deb` / `rpm`) التي تجمع المحركات البديلة |
| `TaxonomySourceLabels` | `{ categories, groups, repositories }` لوصف مصادر التصفح |
| `BackendUiMeta` | `{ console_title, taxonomy_source_labels, no_plan_message, meta_remove_hint, local_pkg_extensions, required_modules_hint }` |
| `AddonsOnlyEngine` | `PackageEngine` مدمج لـ `Zypper` و`Nix` (`Capabilities::ADDONS_ONLY`) و`None` (`Capabilities::NONE`) |

## دوال `PackageEngine`

| المجموعة | الدوال | ملاحظات |
|---|---|---|
| الهوية والإعدادات | `kind()`، `display_name()`، `is_available_on_this_system()`، `capabilities()`، `available_engines()`، `active_engine_id()`، `set_sub_engine(engine)`، `set_engine_by_id(id)`، `unavailable_engine_notice(id)`، `invalidate_caches()` | تُعيد `available_engines()` الخيارات الصالحة للتوزيعة المكتشفة فقط؛ وتبدّل `set_sub_engine` بين `Direct` و`Libalpm` على Arch؛ و`unavailable_engine_notice` تصوغ رسالة معرّف محفوظ لا يقدّمه هذا البناء بدل أن تحمل الواجهة نصًا خاصًا بـArch |
| العرض والروابط | `ui_metadata()`، `package_url(repo, name)` | تُبقي عناوين الطرفية ومصادر التصفح وفلتر AUR وروابط الحزم خارج `tux-ui` |
| الاستعلامات | `search(query)`، `packages_by_name(names)`، `exact(name)`، `details(name)`، `local_package(path)`، `is_valid_local_package(path)`، `installed_list()`، `installed_names()`، `updates()`، `downgrade_check()` | تتحقق `is_valid_local_package` من الامتدادات الخاصة بالخلفية (`.pkg.tar.*` و`.deb` و`.rpm`) |
| التصنيف | `list_categories()`، `list_groups()`، `list_repositories()`، `repositories()`، `groups()`، `taxonomy()`، `taxonomy_section(kind)`، `taxonomy_packages(kind, id)` | تمتلك المحركات ذاكرتها المؤقتة الداخلية للتصنيف، وتُفرَّغ عبر `invalidate_caches()` |
| المعاملات | `install(name, weights, emit)`، `install_file(path, weights, emit)`، `remove(name, mode, emit)`، `system_upgrade(emit)`، `system_downgrade(emit)`، `downgrade(packages, emit)`، `run_operation(op, weights, emit)` | تُعيد كل منها `OperationHandle` تُعيد دالة `wait()` خاصتها رمز الخرج (`0` = نجاح) |

كل `Package` يحمل `installed_version` و`update_available`. وكلما امتلك استعلام
إصدار مرشّحاً من المستودع وإصداراً محلياً معاً (البحث، و`exact` /
`packages_by_name`، والتصنيف، وقوائم المثبّت التي تملك بيانات مزامنة)، يقارنهما
المحرك بقواعد الإصدارات الأصلية (`vercmp` لـ pacman/libalpm، ومقارنة Debian
لـ APT، و`rpmvercmp` لـ DNF). ولا يرفع العلم إلا إصدار مستودع أحدث تماماً؛ أما
الصف المبني من بيانات محلية وحدها فيبقيه `false`. وترسم الواجهة زر **Update**
في الصفحة من العلم، وتنشر نفس `InstallRequested` أحادي الحزمة المستخدم للتثبيت،
ويحلّه المحرك كترقية. وفتح صفحة يطلب الصف الدقيق من المحرك، فتصلها الحالة
الموثوقة حتى لو لم يحملها صف القائمة. ولا يشتق أي مستدعٍ التحديثات من قائمة
`Updates` ولا يقارن الإصدارات بنفسه.

## التنفيذات

| الحزمة | النوع | `BackendKind` | ملاحظات |
|---|---|---|---|
| `tux-pacman` | `PacmanEngine` | `Pacman` | التنفيذ المرجعي عبر CLI (`pacman`، `/var/lib/pacman`، `tux_pacman::progress::ProgressTracker`) |
| `tux-libalpm` | `ArchEngine` | `Pacman` / `Libalpm` | يبدّل بين `PacmanEngine` (`Direct`) و`libalpm` داخل العملية مع مساعد ذو امتيازات (`--engine-transaction`) |
| `tux-apt` | `AptEngine` | `Apt` | `apt-cache` / `apt-get` / `dpkg`، و`/var/lib/dpkg/status`، و`/etc/apt/sources.list*`، ومجموعات الأقسام، وفئات AppStream، و`tux_apt::progress::ProgressTracker` |
| `tux-dnf` | `DnfEngine` | `Dnf` | `dnf` (DNF4 وDNF5) / `rpm`، ومجموعات comps، و`/etc/yum.repos.d/*.repo`، وفئات AppStream، و`rpmvercmp`، و`tux_dnf::progress::ProgressTracker` |
| `tux-prime-package-manager` | `AddonsOnlyEngine` | `Zypper`، `Nix`، `None` | إجابات حزم فارغة؛ ولا تزال السكربتات المستقلة تعمل عبر كتالوج `tux-search` |

## إضافة خلفية جديدة

1. أنشئ `crates/tux-<manager>` (`crate-type = ["rlib"]`) تعتمد على `tux-abi` فقط (و`tux-appstream` عند استخدام فئات AppStream). أضفها إلى `members` في مساحة العمل وإلى `[workspace.dependencies]`.
2. أبقِ كل استدعاءات الأوامر وتحليل المخرجات والأخطاء و`ProgressTracker` خاصة داخل تلك الحزمة. أضف `pub const BACKEND_MARKER: &str = "tux-backend-marker:<key>";` و`log::trace!("{}", BACKEND_MARKER)` في `new()` الخاصة بالمحرك؛ فـ`packaging/verify-build.sh` يجد الخلفية داخل الملف الثنائي بهذا النص.
3. نفّذ `PackageEngine` لـ `<Manager>Engine`؛ وأبلغ عن المنظومة عبر `kind()` وعن العائلة عبر `EngineOption::family` (`tux_abi::package_engine::family`).
4. في `tux-prime-package-manager`: اعتماد اختياري وميزة Cargo `<manager>`، وفرع `#[cfg(feature = "<manager>")]` في كل من `build_engine` و`manager_present` و`compiled_in` (و`detect_automatic` لمدير أساسي جديد). لا تُضف فروع خلفية إلى `tux-ui` أو `tux-search` أو `tux-install` أو `tux-script` أو `tux-thumbnail`.
5. يتعلّم `build.sh` (`KNOWN_BACKENDS`) و`packaging/verify-build.sh` (`ALL_BACKENDS`) المفتاح الجديد.

**المدير الأساسي الجديد** (أي `BackendKind` جديد) يمسّ `tux-abi` أيضًا: `BackendKind` (`key` و`from_key` و`display_name`)، وثابت `Capabilities::<MANAGER>`، و`Backend::new`، و`paths::for_backend`، وتعيين `family::of`؛ لأن `BackendKind` هو أيضًا مفتاح مجلدات `data/`. أما **محرك بديل لمنظومة موجودة** (PackageKit على Debian) فلا يحتاج شيئًا من ذلك: يبلّغ عن `BackendKind` الموجودة وعائلة، راجع [ENGINE_FAMILIES.md](ENGINE_FAMILIES.md).

## عائلات المحركات ومديرو الحزم الثانويون

المحركات التي تدير صيغة الحزمة نفسها بدائل، وتُجمع عبر `EngineOption::family` (`arch` و`deb` و`rpm`)؛ ولا يظهر مبدّل الإعدادات إلا عندما تضم عائلة ما عضوان صالحان أو أكثر. ومديرو الحزم الثانويون (Flatpak وSnap) فئة مختلفة بسمة خاصة بهم، `SecondPackageManager`، ولا يُخلطون أبدًا في `available_engines()`. التفاصيل والسجل والهياكل الحالية في [ENGINE_FAMILIES.md](ENGINE_FAMILIES.md).

وتتيح `PackageEngine::unavailable_engine_notice(id)` للمحرك صياغة رسالة معرّف محفوظ لا يقدّمه هذا البناء (ويستخدمها محرك Arch لـ`libalpm`)، فلا تحمل الواجهة نصًا خاصًا بأي محرك.
