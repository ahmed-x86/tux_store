# عائلات المحركات والمحركات البديلة ومديرو الحزم الثانويون

سؤالان مختلفان نُبقيهما منفصلين عمدًا.

## 1. محركات بديلة لنفس المنظومة (العائلات)

**العائلة** هي *صيغة الحزمة* التي يديرها المحرك: `arch` و`deb` و`rpm`
(`tux_abi::package_engine::family`). محركات العائلة الواحدة بدائل لبعضها: على Arch
محرك Direct pacman وlibalpm؛ على Debian/Ubuntu المحرك `tux-apt` و(مخطَّط) PackageKit؛
وعلى Fedora المحرك `tux-dnf` وPackageKit.

- يحمل `EngineOption` الحقل `family`. يبقى `BackendKind` مفتاح مجلدات `data/` والفهارس؛
  والمحرك يبلّغ عن المنظومة التي يخدمها عبر `PackageEngine::kind()`، فـ PackageKit على
  Debian يُرجع `Apt` وتعمل فئات apt وسكربتاتها وقوائمها المخفية دون شجرة بيانات جديدة.
- الدالة `family_engine_options(kind, own_options)` في `tux-prime-package-manager`
  ترجع خيارات المحرك نفسه مع البدائل المترجمة من نفس العائلة التي هي *قابلة للاختيار*
  وأداتها موجودة. و`switcher_visible(options)` تكون صحيحة فقط حين تضم عائلة ما عضوين
  أو أكثر، فلا يظهر مبدّل المحرك إن لم يوجد خيار حقيقي. خطوة التجميع دالة نقية
  `group_options` ولها اختبارات وحدة.
- الاختيار بالمعرّف: `Message::EngineChanged{engine_id}` ثم
  `PackageEngine::set_engine_by_id`. المعرّفات المحفوظة لم تتغير (`direct` و`libalpm`)
  فملفات `config.json` القديمة تعمل.

### PackageKit (هيكل أولي)

الـ crate: `crates/tux-packagekit` والميزة `packagekit`. يتبع وصفة
[ENGINE_TRAIT.md](ENGINE_TRAIT.md) لكنه لا ينفّذ شيئًا بعد: التوفر =
وجود `pkcon` في `PATH`، والاستعلامات فارغة، و`Capabilities::NONE`. السجل يعلّمه
`selectable: false` فلا تعرضه الإعدادات. وسيلة النقل المخطَّطة: سطر أوامر `pkcon`
(بدون مكتبة C)؛ والبديل عميل D-Bus إن كان خرج `pkcon` خشنًا. **غير موصول:** تبديل
وحدة تعمل من محرك `tux-apt` إلى محرك crate أخرى. اليوم تملك الوحدة كائن محرك واحدًا
والتبديل يحدث *داخله* (Direct ↔ libalpm)؛ تبديل الكائن نفسه
(`RwLock<Arc<dyn PackageEngine>>` في `tux-search` و`tux-install` و`tux-ui`) هو العمل
المتبقي قبل جعل PackageKit قابلًا للاختيار.

## 2. مديرو الحزم الثانويون (Flatpak وSnap)

مدير الحزم الثانوي **يُكمل** المدير الأساسي ولا يستبدله، فهو فئة منفصلة: السمة
`tux_abi::second_package_manager::SecondPackageManager` والـ crate
`tux-second-package-manager` (ميزة Cargo ومجلد مستقل لكل مدير) والدالتان
`second_package_manager_registry()` و`second_package_manager_infos()`. لا يظهرون
في `available_engines()`، ولا يُضاف لـ `Capabilities` بت لهم (فهي تصف المحرك
الأساسي الوحيد).

أسباب السمة المنفصلة: لا تصنيف توزيعة، وتثبيت على مستوى المستخدم في Flatpak مقابل
root في Snap، ومعرّفات أصلية ليست أسماء حزم التوزيعة وقد تتعارض معها، وإمكانية عمل
عدة مديرين معًا. معرّفات حزمهم مركّبة:
`second_package_id("flatpak", "org.mozilla.firefox")` ← `flatpak:org.mozilla.firefox`.
ونتائجهم تعيد استخدام `Package` (والحقل `repo` يسمّي المصدر).

الهيكل الأولي يبلّغ عن التوفر فقط (`flatpak` / `snap` في `PATH`)؛ الاستعلامات
والعمليات هي الافتراضي في السمة ("غير مدعوم"). الإعدادات تعرض الآن قسم
"Second package manager settings" (يظهر فقط عند بناء مدير ثانوي واحد على الأقل)
مع صفحة قائمة وصفحة إعدادات فارغة لكل مدير. **غير منجز:** تفعيلها/تعطيلها في
`config.json`، وتمديد الناقل (حقل `source` افتراضي في طلبات البحث والتفاصيل
والتثبيت) لدمج نتائجها في البحث. كما أن Flatpak/Flathub يُشحن اليوم كسكربت إضافة
مستقل يثبّت Flatpak نفسه؛ المدير الثانوي معنيّ بالتصفح والتثبيت *عبر* Flatpak
المثبّت، فلا تعارض بينهما.
