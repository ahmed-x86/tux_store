> ترجمة عربية لملف [DOCS/ARCHITECTURE.md](../DOCS/ARCHITECTURE.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# البنية المعمارية

تطبيق Tux Store هو **ملف تنفيذي صغير مع مجموعة من المكتبات المشتركة**. لا يحتوي الملف التنفيذي على أي منطق تطبيقي؛ فكل ميزة موجودة في ملف `libtux_*.so` يُحمّل عند بدء التشغيل ويتواصل مع بقية المكتبات عبر ناقل رسائل واحد.

```
                  ┌──────────────────────── tux-store (host) ────────────────────────┐
                  │  dlopen libtux_*.so · owns the Hub · hands the main thread to UI  │
                  └───────┬───────────────────────────────────────────────┬───────────┘
                          │ publish / deliver (JSON over a C ABI)          │
   ┌────────────────┬─────┴───────────┬────────────────────┬───────────────┴──────┐
   │ libtux_ui.so   │ libtux_search.so│ libtux_thumbnail.so│  libtux_install.so   │
   │ Slint window   │ catalog, search,│ icons, covers,     │  PackageEngine tx    │
   │ + UI state     │ details, lists  │ cache, network     │  + live progress     │
   └────────────────┴─────────────────┴────────────────────┴──────────────────────┘
        GUI + bus modules (tux-ui, tux-search, tux-install, …) call only the
        PackageEngine middle layer (tux-prime-package-manager), which detects the
        host manager once at startup and routes to one of:
        tux-pacman | tux-libalpm | tux-apt | tux-dnf | AddonsOnlyEngine
```

## لماذا المكتبات المشتركة؟

- يُبنى كل جانب ويُختبر ويُستبدل على حدة.
- يبقى المضيف بضع مئات من الأسطر؛ ولا يمكن لخطأ في أحد الوحدات أن يُسقط العملية لأن كل نقطة دخول في ABI مغلّفة بـ `catch_unwind` (لذلك يُعد `panic = "unwind"` إلزامياً في ملف تعريف الإصدار).
- إن الـ ABI هو C + JSON بسيط، لذا لا يلزم بناء الوحدات بإصدار المُصرّف نفسه.

## الطبقة الوسطى لمحرك الحزم (`tux-prime-package-manager`)

يقع كشف مدير الحزم وتوجيهه وحدود السمة `PackageEngine` جميعها في `crates/tux-prime-package-manager` (مع تعريف السمة وأنواعها المشتركة في `tux-abi::package_engine` لمنع الاعتماد الدائري في Cargo):

- تكتشف `tux_prime_package_manager::detect_engine()` مدير الحزم المثبّت مرة واحدة عند بدء التشغيل (مع احترام `TUX_BACKEND` متى كان متوفرًا على الجهاز) وتُعيد `Box<dyn PackageEngine>` (`ArchEngine` أو `AptEngine` أو `DnfEngine` أو `AddonsOnlyEngine`).
- تعتمد `tux-ui` و`tux-search` و`tux-install` و`tux-script` و`tux-thumbnail` على `tux-abi` و`tux-prime-package-manager` فقط — أي أنها لا تحتوي أي فروع `if backend ==` / `match backend`، ولا تستورد `tux-pacman` أو `tux-apt` أو `tux-dnf` أو `tux-libalpm`.
- تبقى أوامر سطر الأوامر، وقارئات قاعدة البيانات المحلية، وتنسيق الأخطاء، ومحلّلات سطور `ProgressTracker` خاصة داخل حزمة كل خلفية (`tux-pacman`، `tux-libalpm`، `tux-apt`، `tux-dnf`).
- تأتي نصوص العرض في الواجهة (خيارات المحرك في الإعدادات، عنوان الطرفية، مصادر التصنيف، رسائل عدم توفر الخطة، ظهور فلتر الحزم الخارجية، امتدادات الحزم المحلية، وروابط الويب) من `PackageEngine::ui_metadata()` و`PackageEngine::package_url()`.

راجع [ENGINE_TRAIT.md](ENGINE_TRAIT.md) للسمة الكاملة وخريطة التنفيذ.

## الحزم (Crates)

راجع الجدول في [README.md](README.md#module-map).

## المضيف (`tux-store`)

1. يختار دليل الوحدات: `$TUX_MODULE_DIR`، ثم دليل الملف التنفيذي، ثم `<exe>/../lib/tux-store`.
2. يكتشف مدير الحزم مرة واحدة، ثم يستدعي `dlopen` للوحدات التي تحتاجها الآلة فقط: الوحدات الأساسية وأي وحدة يطابق اسمها الـ backend النشط. في الشجرة الحالية أصبحت الـ backends (`tux-pacman` و`tux-libalpm` و`tux-apt` و`tux-dnf`) مكتبات rlib تربطها `tux-prime-package-manager` داخل المضيف وداخل كل ملف `libtux_*.so`؛ لا توجد وحدات `libtux_apt.so` / `libtux_dnf.so` منفصلة، لذا لا يهمّ مرشّح الاسم إلا للملفات القديمة. لذلك يُحدَّد وجود كل backend وقت **الترجمة** (ميزة Cargo لكل backend، راجع [BUILD_CONFIGURATION.md](BUILD_CONFIGURATION.md))، ثم يختار الاكتشاف وقت التشغيل من بين المترجَم. وأي وحدة backend قديمة لمدير آخر تُتجاهَل **قبل** `dlopen`. ولكل ملف مختار يتحقق من `tux_module_abi_version()` ثم يستدعي `tux_module_create(&HostApi)`.
3. يجد الوحدة التي تُعيد `tux_module_main_loop()` القيمة 1 (واجهة المستخدم) ويستدعي `tux_module_run()` خاصتها على الخيط الرئيسي. ويبقى محجوزاً حتى إغلاق النافذة.
4. يُعلّم كل وحدة بأنها غير حيّة (حتى لا تُسلَّم رسائل أخرى)، ثم يدمرها بترتيب معكوس.

لا تُفرَّغ المكتبات من الذاكرة أبداً (**لا يُستدعى `dlclose`**): فـ Slint/winit يتركان هادمات خاصة بالخيوط وحالة عامة يجب أن تبقى بعد إلغاء التحميل.

### C ABI (تُصدَّر من كل وحدة — وتُنشأ بواسطة `export_module!`)

```
tux_module_abi_version() -> u32
tux_module_name()        -> const char*
tux_module_main_loop()   -> u32                    // 1 only for the UI
tux_module_create(const HostApi*) -> void*
tux_module_message(void*, const u8*, usize)        // one JSON-encoded Message
tux_module_run(void*)                              // main thread, UI only
tux_module_destroy(void*)
```

تحمل `HostApi` (من المضيف إلى الوحدة) الدالتين `publish(ctx, bytes, len)` و `log(ctx, level, target, msg)`.

## نموذج الخيوط

| الخيط | المهمة |
|---|---|
| الرئيسي | `main` الخاص بالمضيف، ثم حلقة أحداث Slint (داخل `libtux_ui.so`) |
| أي خيط (خيط الناشر) | `Module::on_message` — يجب أن يعود بسرعة |
| عمّال لكل طلب | `tux-search` ينشئ خيطاً قصيراً لكل طلب؛ ويفوز البحث الأحدث عبر عدّاد جيل |
| `thumb-local` + 8 `thumb-net-*` | مراحل جلب الأيقونات (راجع [ICON_FETCHER.md](ICON_FETCHER.md)) |
| خيط التثبيت + مضختان | معاملة واحدة في كل مرة؛ وقارئا stdout/stderr |

## الحدود بين Rust ↔ Slint

حالة الواجهة هي قيمة `State` واحدة في `thread_local!` على خيط الواجهة.

- **Slint → Rust:** تستدعي ردود النداء `with_state(|st| st.method(..))`.
- **الناقل → Rust:** يستدعي `UiModule::on_message` الدالة `state::dispatch(msg)`، التي تستخدم `slint::invoke_from_event_loop` للقفز إلى خيط الواجهة ثم تنفّذ `State::handle(msg)`.
- **Rust → Slint:** تعيش بيانات القوائم في `Rc<VecModel<_>>` الذي تحمله `State` وترتبط مرة واحدة بـ `State::bind`؛ أما الحالات القياسية فتستخدم دوال الإسناد المولّدة `ui.set_*`.

بُنى Slint هي قيم عادية؛ وتتبع الواجهة نمط القراءة-التعديل-الكتابة لها (`get_current_install()` → تعديل → `set_current_install()`).

## التدفقات النموذجية

**فتح حزمة** — الواجهة ترسل `DetailsRequested` → ينفّذ البحث `pacman -Sp` و`-Si` → `DetailsReady` → تعرض الواجهة النتائج؛ ويستمع المثبّت إلى ذلك ويخزّن أحجام الحزمة مؤقتاً.

**التثبيت** — الواجهة ترسل `InstallRequested` → يُصدر المثبّت `OperationStarted` و`OperationOutput…` و`OperationProgress…` و`OperationFinished` → تحدّث الواجهة الشريط والطرفية وتقلب علم *installed* في كل قائمة؛ ويتخلّص البحث من ذاكرته المؤقتة.

**لقطات الشاشة** — الواجهة ترسل `ScreenshotsRequested` عند فتح صفحة حزمة → تستخدم وحدة الصور المصغّرة الملفات المحلية أو الذاكرة المؤقتة أو التنزيل من Flathub → `ScreenshotsReady{images}` (يتكرر مع وصول الصور) → يُستبدل نموذج شريط العرض. راجع [SCREENSHOTS.md](SCREENSHOTS.md).

**الأيقونة** — الواجهة ترسل `IconRequested` (مرة واحدة لكل حزمة، فقط عندما تدخل إحدى بطاقاتها منطقة العرض أو تُفتح صفحتها) → تحلّ وحدة الصور المصغّرة الأيقونة دون اتصال أو بطلب HTTP واحد → `IconReady{path}` → تحدّث الواجهة كل بطاقة مرئية.

**الغلاف** — الواجهة ترسل `CoversRequested` لسرد ما هو موجود على القرص بالفعل → `CoversReady` (قد لا تحتوي الأغلفة البعيدة على صور بعد) → عند عرض أحد هذه الأغلفة، ينزّل `CoverImagesRequested{name}` صور ذلك الغلاف → تحدّث `CoverImagesReady` اللافتة إذا كانت لا تزال ظاهرة.

**التصنيف** — تُرسل صفحة الدرج التي تُفتح أولاً `TaxonomySectionRequested{kind}` → يكتشف البحث/التصنيف ذلك القسم فقط → `TaxonomySectionReady{kind, entries}`. ولا تُلمس الأقسام الأخرى حتى تُفتح صفحاتها.

### التحميل الكسول

يطلب بدء التشغيل الصفحة الرئيسية وقائمة الأغلفة فقط؛ وكل شيء آخر يتبع ما هو مرئي. تُبلّغ الشبكات والرفوف عن نطاق الفهارس المرئي، ويُكتشف القائمة الجانبية لكل قسم على حدة، وتتبع لقطات الشاشة صفحة الحزمة المفتوحة، وتبقى القوائم الكبيرة مقسّمة إلى صفحات. راجع [LAZY_LOADING.md](LAZY_LOADING.md) للجدول الكامل ولـ `TUX_LAZY_STATS=1`.

## أين تُوجد الأشياء وقت التشغيل

| العنصر | يُبحث عنه بالترتيب |
|---|---|
| الوحدات | `$TUX_MODULE_DIR`، دليل الملف التنفيذي، `<exe>/../lib/tux-store` |
| البيانات | `$TUX_DATA_DIR`، `<exe>/../share/tux-store`، `<exe>/../../data`، `<exe>/data`، `./data` |
| الذاكرة المؤقتة / الإعدادات | `~/.cache/tux-store`، `~/.config/tux-store` (يحترم `XDG_*`) |

أول مرشّح للبيانات يحتوي على `pacman/categories.json` هو الذي يفوز
(وما زال `categories.json` المسطّح القديم مقبولًا كاحتياط). وهذا ما يسمح للأرشيف المحمول بالعمل في مكانه ولناتج `cargo build` بالعمل من شجرة المصدر.

## إضافة وحدة

1. أنشئ `crates/tux-foo` مع `crate-type = ["cdylib"]` واعتمادية على `tux-abi`.
2. `impl Module for Foo { fn create(bus) …; fn on_message(&self, msg) … }`
3. ضع `tux_abi::export_module!(Foo, "foo");` في جذر الحزمة (`lib.rs`).
4. أضف الحزمة إلى `members` في مساحة العمل. يلتقط المضيف `libtux_foo.so` بالاسم. وإذا كان `foo` مفتاح مدير حزم (`apt`، `dnf`، …) فالوحدة خاصة بهذا الـ backend ولا تُحمَّل إلا عندما يكون هو النشط.
5. تُضاف أنواع الرسائل الجديدة إلى `tux_abi::message::Message` (راجع [MESSAGE_BUS.md](MESSAGE_BUS.md)).
