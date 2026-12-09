> ترجمة عربية لملف [DOCS/UI_LAYER.md](../DOCS/UI_LAYER.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# طبقة الواجهة (`tux-ui`)

الملفات: `crates/tux-ui/ui/*.slint`, `crates/tux-ui/src/{lib,app,state,convert,console,config,links}.rs`, `build.rs`

الواجهة مبنية بـ [Slint](https://slint.dev)، وتُترجم عبر `slint-build` من `ui/main.slint` وتُضمَّن بـ `slint::include_modules!()`. لا توجد على الجانب Rust سوى العناصر **المُعاد تصديرها من `main.slint`** (`export { … }`).

## ملفات Slint

| الملف | المحتوى |
|---|---|
| `theme.slint` | `global Theme` (لوحة ألوان Catppuccin، `is-dark`، 14 `accents`) |
| `types.slint` | التعدادات `AppView` و`OpPhase` و`OpKind` وكل البُنى `Ui*` |
| `components.slint` | `PillButton`, `TopBar`, `SearchBox`, `TabButton`, `HScrollBar`, `AppCard`, `SuggestionCard`, `AppRow`, `PackageGrid`, `DepRow`, `CoverCarousel`, `ProgressCard`, `DowngradeDialog`, `ConsoleOverlay` |
| `home_tab.slint` | `HomeTab` — لافتة + `AppRow` واحد لكل قسم |
| `installed_tab.slint` | `InstalledTab` — شبكة مقسّمة إلى صفحات وقابلة للتصفية |
| `update_tab.slint` | `UpdateTab` — قائمة التحديثات + *تحديث الكل* + التقدم |
| `details_view.slint` | `DetailsView` + حوار الإزالة |
| `addons_store.slint` | `AddonsStore` |
| `settings_view.slint` | `SettingsView` |
| `main.slint` | `MainWindow`: التنقل، البحث، التبويبات، الطبقات العائمة |

اللبنات المشتركة تحل محل التكرار الأصلي: `TopBar` واحد (تذهب العناصر التابعة إلى اليمين عبر `@children`)، و`PackageGrid` واحد للبحث والمثبّت والإضافات، و`ProgressCard` واحد للتثبيت والإزالة وكل صيغ التحديث/التخفيض، و`HScrollBar` واحد لكل رف أفقي.

## الأنواع المشتركة

```slint
UiPackage        { name, pretty-name, repo, version, description, installed, installed-version, update-available, icon: image, is-same-name }
UiSection        { title, packages: [UiPackage] }
UiPackageDetails { app-size-str, dependencies, installed-deps-size-str, new-deps-size-str,
                   download-size-str, installed-ratio, new-ratio, app-ratio,
                   total-download-str, total-installed-str, net-upgrade-str, is-loading, plan-ok }
UiInstallState   { phase: OpPhase, kind: OpKind, success, progress, deps-ratio, target }
UiSpecialCase    { is-special, type-name, items: [UiAddon], is-addon-for }
UiUpdate         { name, old-version, new-version }
UiDowngrade      { name, repo, local-version, repo-version, checked }
```

كل الأحجام تصل مُنسّقة مسبقًا وكل النسب محسوبة مسبقًا (`convert.rs`): ملفات `.slint` تقتصر على التخطيط فقط.

`UiInstallState.target` هو اسم الحزمة، أو `"@upgrade"` لترقية النظام أو تخفيض النظام أو تخفيض محدد. تعرض المشاهدات بطاقة التقدم فقط عندما يطابق `target` ما تعرضه، فلا تظهر عملية تحديث جارية في صفحة حزمة غير ذات صلة.

## واجهة `MainWindow`

- **خصائص الحالة:** `view: AppView`, `active-tab`, `search-query`, `installed-filter`, `show-console`.
- **خصائص البيانات (تُضبط من Rust):** النماذج والسلاسل المدرجة في `main.slint`.
- **الاستدعاءات الراجعة (من Slint إلى Rust):** `search-edited`, `search-submitted`, `home-clicked`, `tab-changed`, `app-clicked`, `back-clicked`, `install-clicked`, `install-file-clicked`, `update-clicked`, `remove-clicked(flag)`, `open-url`, `addon-clicked`, `view-all-addons-clicked`, `request-more-results`, `request-more-installed`, `installed-filter-edited`, `refresh-updates`, `upgrade-all`, `downgrade-continue`, `downgrade-all`, `downgrade-selected`, `downgrade-cancel`, `downgrade-toggle(i)`, `cover-prev/next/clicked`, `theme-changed`, `clear-icon-cache`.
- `copy-text(string)` — دالة عامة تنسخ عبر `TextInput` مخفي للقراءة فقط (`select-all()` + `copy()`)، وتعمل على X11 وWayland دون تبعيات إضافية.

## جانب Rust

### `state.rs`

`State` يملك كل نماذج ومخبآت خيط الواجهة: خريطة الأيقونات، ونماذج الأقسام/البحث/المثبّت/الإضافات/الاقتراحات، والأغلفة، والسجل، وتفاصيل آخر حزمة، ومخزن وحدة التحكم. و`State::handle(Message)` هو المكان الوحيد الذي تُطبَّق فيه نتائج الناقل. أبرز النقاط:

- **تُهمَل الإجابات القديمة:** تحمل نتائج البحث استعلامها؛ ويتحقق قسم التفاصيل/الإضافات من أن الحزمة ما زالت هي الحالية.
- **لقطات الشاشة:** `open_package` يمسح نموذج `screenshots` وينشر `ScreenshotsRequested`؛ و`on_screenshots` يحمّل الملفات ويستبدل النموذج (`current-screenshots`, `[image]`). لا تُطلب لقطات الشاشة إلا هنا، أبدًا في الخلفية. و`ScreenshotGallery` (في components.slint) هو المنزلق: Flickable، وسهمان، و`HScrollBar`.
- **الأيقونات مدفوعة بالمنظور (viewport):** `request_icons` ينشر `IconRequested` واحدًا لكل حزمة مرة واحدة طوال التشغيل؛ و`on_icon` يحمّل الملف مرة واحدة، يخزّن `Image`، ويصلح كل صف في النماذج يحمل ذلك الاسم. تُبلّغ الشبكات والأرفف عن نطاق الفهارس المرئي عبر استدعاءات `*-icons-needed` (ترسل الصفحة الرئيسية صف الرف أيضًا)، وتُبلّغ صفوف القائمة الجانبية عن مفتاح أيقونتها عبر `browse-icon-needed`. لا يُطلب شيء خارج الشاشة. وبعد مسح المخزن، تجعل `icon-refresh-tick` البطاقات المرئية تطلب مجددًا.
- **التصنيف عند الطلب:** لم تعد الواجهة ترسل `TaxonomyRequested` عند بدء التشغيل. يرسل `request_taxonomy(kind)` رسالة `TaxonomySectionRequested` عند فتح صفحة من القائمة الجانبية لأول مرة، ويخزّن كل `kind` على حدة؛ وتغيير المحرك أو انتهاء عملية يمسح هذا المخزن.
- **الأغلفة عند الطلب:** `CoversReady` تسرد الأغلفة من القرص (البعيدة منها التي لا تملك صورًا بعد). يفكّ `show_cover` ترميز الغلاف المرئي فقط؛ وإن لم تكن له صور محلية يرسل `CoverImagesRequested`، و`on_cover_images` يدمج الإجابة.
- **إحصاءات التحميل الكسول:** اضبط `TUX_LAZY_STATS=1` لتسجيل العدّادات عند الخروج (أيقونات محمّلة/مطلوبة، حزم مُنشأة، لقطات شاشة، أغلفة، أقسام تصنيف، عمليات). راجع [LAZY_LOADING.md](LAZY_LOADING.md).
- **التقسيم إلى صفحات:** `Paged` (35 نتيجة بحث أولًا، ثم 20 لكل نقرة؛ و60 للمثبّت، ثم 60).
- **سجل التنقل:** فتح حزمة من اقتراح أو إضافة يدفع الحزمة الحالية؛ و*رجوع* يُخرجها، وعند الخواء يعود إلى الرئيسية.
- **الاقتراحات:** حتى 8، مع تفضيل حزم قسم الصفحة الرئيسية نفسه.
- **العمليات:** يرفض `begin_operation` البدء أثناء عمل جارٍ؛ وعند النجاح تُحدَّث علامة *installed* في كل القوائم.
- **تحديث حزمة واحدة:** فتح أي صفحة حزمة يطلب أيضاً الصف الدقيق من المحرك. ولا تعرض الصفحة **Update** إلا عندما يضع المحرك علم `update_available`، بجانب **Remove** العادي؛ و`update_current` ينشر `InstallRequested` (تثبيت حزمة مثبّتة ترقية)، ويوسم التقدم بـ `OpKind::Update`، وبعد النجاح يطلب الصف الدقيق وقائمة التحديثات مجدداً. تنسخ الواجهة `installed-version` / `update-available`؛ ولا تقارن الإصدارات ولا تشتقها من `UpdatesReady`. وتُهمل إجابات الصف الدقيق التي طُلبت لصفحة غادرها المستخدم بدل إعادة فتحها.
- **حوار التخفيض:** *تحديث الكل* يرسل أولًا `DowngradeCheckRequested`. و`on_downgrade_check` إما يبدأ تحديثًا عاديًا (لم يُعثر على شيء، أو فشل الفحص) أو يفتح `DowngradeDialog` مع تحديد كل صفوف `UiDowngrade`. وشاشة الاختيار تقابل `downgrade_continue` و`downgrade_all` و`downgrade_selecting`؛ أما شاشة التحديد فتبدّل الصفوف وتحدّث `downgrade_selected_count` وترسل `DowngradeRequested` بالأسماء المحددة. راجع [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).

### `app.rs`

ينشئ النافذة، ويحمّل السمة المحفوظة، ويربط النماذج، وينصّب الحالة، ويوصل الاستدعاءات الراجعة، ويشغّل مؤقّتين ويدير حلقة الأحداث. الكتابة في البحث **مؤجَّلة 250 مللي ثانية**؛ وEnter يبحث فورًا. وتُقرأ `tux-store openpackage <name>` هنا من `std::args()` وتُنشر كـ `ExactRequested`.

### `console.rs`

يفسّر `ConsoleBuffer` الرمز `\r` كـ «رجوع إلى بداية السطر» كي يحتفظ شريط التقدم بسطر واحد؛ ويزيل رموز ANSI؛ ويحدّد الحجم بـ 200 000 بايت (يتخلص من النصف الأقدم عند حدّ سطر). تنسخ الحالة ذلك إلى Slint مرة كل **100 مللي ثانية** على الأكثر.

### `config.rs`, `links.rs`

الإعداد هو `~/.config/tux-store/config.json` (`{"dark": true, "engine": ..., "reduce_motion": false}`). يُحقق حقل `engine` مقابل `PackageEngine::available_engines()` عند بدء التشغيل فلا يظهر `"direct"` أبدًا على الأنظمة غير المبنية على Arch. و`links::package_url(repo, name)` يفوّض إلى `tux_prime_package_manager::detect_engine().package_url(repo, name)`؛ و`links::open` يستخدم `xdg-open` وينتظر الابن.

### فصل الواجهة عن الخلفية (`Settings`, `Browse`, `Installed`, `Console`)

- تعرض `SettingsView` قائمة `engine-options: [UiEngineOption]` القادمة من `PackageEngine::available_engines()` (`Direct pacman` / `libalpm` على Arch، و`DNF` فقط على Fedora، و`APT` فقط على Debian/Ubuntu).
- تأتي خصائص `Strings.console-title` و`Strings.no-install-plan` و`Strings.meta-remove-note` و`required-modules` وعناوين مصادر التصفح (`from AppStream`، `from dnf groups`، `from yum.repos.d`، `from sources.list`...) جميعها من `PackageEngine::ui_metadata()`. وتُصفّي أزرار `All` / `Add-ons` / `Non add-ons` في تبويب المثبّت القائمة في Rust (`set_installed_type_filter`): الإضافة المثبّتة هي حزمة سكربت (`repo == "script"`)، وما عداها حزمة عادية.
- ترسل خيارات الإزالة في `DetailsView` مفاتيح مجردة (`"basic"`، `"reset"`، `"clean"`، `"force"`، `"complete"`) بدل أعلام `pacman`.

## فتح ملف حزمة محلي

النقر بالزر الأيمن على ملف حزمة محلي (`.pkg.tar.*` أو `.rpm` أو `.deb`) ← *فتح باستخدام ← Tux Store* (إدخال `.desktop` يقبل `%f` ويعلن نوع MIME `application/x-alpm-package` المرفق في `packaging/tux-store-mime.xml`). يقبل CLI أيضًا `tux-store openpkgfile PATH` أو مسار ملف حزمة محلي يتحقق منه `PackageEngine::is_valid_local_package`. يضع `State::open_local_file` صفحة عنصر نائب على الشاشة وينشر `LocalPackageRequested`. تجيب وحدة البحث بـ `LocalPackageReady` (عبر `PackageEngine::local_package`)، وتعرض `DetailsView` الاسم والإصدار والوصف وحجم التثبيت، وشارة «ملف حزمة محلي»، وزر تثبيت (أو إعادة تثبيت) ينشر `InstallFileRequested`. يُعاد استخدام `ProgressCard` للتقدم (target = اسم الحزمة) ووحدة التحكم. تُخفى لقطات الشاشة والتبعيات والإضافات؛ وتظهر الأخطاء في الصفحة. تُقدَّم الصفحة متى دعمت الخلفية النشطة `Details` وكان `install = true`؛ وإلا تظهر رسالة «غير مدعوم بعد».

## السمات

`Theme` متغير عام مع `is-dark`؛ وكل لون خاصية تبدّل بحسبه. ينبغي أن تشير الألوان في ملفات `.slint` إلى `Theme.*`؛ ولا يزال شريط التقدم يستخدم ثلاثة ألوان سداسية حرفية (`#89b4fa`, `#cba6f7`, `#6c7086`) — وهي فرصة جيدة للتنظيف أولًا.

## ملاحظات Slint (للإصدار المستخدم)

- يستخدم `Flickable` الخصائص `content-width` و`content-height` و`content-x` (أسماء `viewport-*` مهملة ويرفضها البناء).
- التخطيط الذي يعتمد حاشيته على `parent.width` بينما يعتمد حجم Flickable الخاص به على التخطيط يُنشئ حلقة ربط؛ استخدم `root.width` للمكوّن الخارجي بدلًا من ذلك (راجع `settings_view.slint`).
- يجب تأهيل قيم التعداد داخل التعابير (`MouseCursor.pointer`).
