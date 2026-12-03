> ترجمة عربية لملف [DOCS/ENGINE_TRAIT.md](../DOCS/ENGINE_TRAIT.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# سمة محرك الحزم (`tux-prime-package-manager`)

الملف: `crates/tux-prime-package-manager/src/lib.rs`

تُعرّف `tux-prime-package-manager` السمة `PackageEngine`، وهي **السمة الوحيدة** المسموح لـ `tux-search` و`tux-install` و`tux-store --dump-taxonomy` باستدعائها للتعامل مع مدير الحزم. الخلفيات الملموسة (`tux-pacman`، `tux-libalpm`، `tux-apt`، `tux-dnf`) تنفّذ هذه السمة؛ وتكتشف `tux-backend` المدير النشط مرة واحدة عند بدء التشغيل وتنشئ `Box<dyn PackageEngine>` المناسب.

## قاعدة الحدود

- **داخل حزمة المحرك:** إنشاء الأوامر (`pacman`، `apt-get`، `dpkg`، `dnf`، `rpm`)، ورفع الصلاحيات (`pkexec` + `script`)، وتحليل المخرجات والأخطاء، وقارئات قاعدة البيانات المحلية، ومقارنة الإصدارات (`vercmp` / `rpmvercmp`)، وتحليل سطور `ProgressTracker` — كلها **تفاصيل تنفيذ خاصة** بهذا المحرك.
- **خارج حزم المحرك:** تحمل `tux-search` و`tux-install` مرجع `Arc<dyn PackageEngine>` (يُنشأ من `tux_backend::detect_engine()`) ولا تتفرّعان على `BackendKind` (`if backend == …` / `match backend`) ولا تربطان `tux-pacman` / `tux-apt` / `tux-dnf` / `tux-libalpm` مباشرة.
- **الناقل والواجهة دون تغيير:** بروتوكول JSON الخاص بـ `tux-abi::Message` و`Capabilities` و`tux-ui` و`*.slint` و`tux-script` لا تتأثر.

## الأنواع المشتركة عند الحدود

| النوع | الدور |
|---|---|
| `Weights` | `HashMap<String, u64>` يربط اسم الحزمة بحجمها المثبّت (بايت) القادم من `DetailsReady` |
| `TxEvent` | `Output(String)` أو `Progress(f64)` يُبَثّان من معاملة جارية |
| `TxEmitter` | `Arc<dyn Fn(TxEvent) + Send + Sync>` — مُستقبل أحداث آمن للخيوط |
| `OperationHandle` | يغلّف إمّا `JoinHandle<i32>` الذي تمّ تشغيله (`spawned`) أو رمز خرج فوري (`finished`)، ويعرض `wait(self) -> i32` |
| `LocalPackageInfo` | `{ package, details, reinstall }` تُعيده `local_package` |
| `TaxonomyPackages` | `{ kind, id, title, subtitle, packages }` تُعيده `taxonomy_packages` |
| `AddonsOnlyEngine` | `PackageEngine` مدمج لـ `Zypper` و`Nix` (`Capabilities::ADDONS_ONLY`) و`None` (`Capabilities::NONE`) |

## دوال `PackageEngine`

| المجموعة | الدوال | ملاحظات |
|---|---|---|
| الهوية ودورة الحياة | `kind()`، `capabilities()`، `set_sub_engine(engine)`، `invalidate_caches()` | تتعامل `set_sub_engine` مع التبديل بين `Direct` و`Libalpm` على Arch (وإشعار `None` في كل المحركات الأخرى) |
| الاستعلامات | `search(query)`، `packages_by_name(names)`، `exact(name)`، `details(name)`، `local_package(path)`، `is_valid_local_package(path)`، `installed_list()`، `installed_names()`، `updates()`، `downgrade_check()` | تتحقق `is_valid_local_package` من الامتدادات الخاصة بالخلفية (`.pkg.tar.*` و`.deb` و`.rpm`) |
| التصنيف | `repositories()`، `groups()`، `taxonomy()`، `taxonomy_section(kind)`، `taxonomy_packages(kind, id)` | تمتلك المحركات ذاكرتها المؤقتة الداخلية للتصنيف، وتُفرَّغ عبر `invalidate_caches()` |
| المعاملات | `install(name, weights, emit)`، `install_file(path, weights, emit)`، `remove(name, mode, emit)`، `system_upgrade(emit)`، `system_downgrade(emit)`، `downgrade(packages, emit)`، `run_operation(op, weights, emit)` | تُعيد كل منها `OperationHandle` تُعيد دالة `wait()` خاصتها رمز الخرج (`0` = نجاح) |

## التنفيذات

| الحزمة | النوع | `BackendKind` | ملاحظات |
|---|---|---|---|
| `tux-pacman` | `PacmanEngine` | `Pacman` | التنفيذ المرجعي عبر CLI (`pacman`، `/var/lib/pacman`، `tux_pacman::progress::ProgressTracker`) |
| `tux-libalpm` | `ArchEngine` | `Pacman` / `Libalpm` | يبدّل بين `PacmanEngine` (`Direct`) و`libalpm` داخل العملية مع مساعد ذو امتيازات (`--engine-transaction`) |
| `tux-apt` | `AptEngine` | `Apt` | `apt-cache` / `apt-get` / `dpkg`، و`/var/lib/dpkg/status`، و`/etc/apt/sources.list*`، و`tux_apt::progress::ProgressTracker` |
| `tux-dnf` | `DnfEngine` | `Dnf` | `dnf` / `rpm`، ومجموعات comps، و`/etc/yum.repos.d/*.repo`، و`rpmvercmp`، و`tux_dnf::progress::ProgressTracker` |
| `tux-prime-package-manager` | `AddonsOnlyEngine` | `Zypper`، `Nix`، `None` | إجابات حزم فارغة؛ ولا تزال السكربتات المستقلة تعمل عبر كتالوج `tux-search` |

## إضافة خلفية جديدة

1. أنشئ `crates/tux-<manager>` تعتمد على `tux-abi` و`tux-prime-package-manager` (وليس على `tux-backend` أبداً).
2. أبقِ كل استدعاءات الأوامر وتحليل المخرجات والأخطاء و`ProgressTracker` خاصة داخل تلك الحزمة.
3. نفّذ `PackageEngine` لـ `<Manager>Engine`.
4. أضف فرع كشف/بناء واحداً في `crates/tux-backend/src/lib.rs` (`build_engine` و`detect_automatic` / `manager_present`). لا تُضف فروع خلفية إلى `tux-search` أو `tux-install`.
