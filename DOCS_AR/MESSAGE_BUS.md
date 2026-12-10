> ترجمة عربية لملف [DOCS/MESSAGE_BUS.md](../DOCS/MESSAGE_BUS.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# ناقل الرسائل

الملف: `crates/tux-abi/src/message.rs`

العدّاد `Message` الوحيد هو كل المفردات. وعلى الشبكة هو JSON بوسم داخلي (`{"type":"SearchRequested","query":"vlc"}`).

## القواعد

- تُسلّم `Bus::publish(&msg)` إلى **كل** وحدة، بما في ذلك المرسل.
- التسليم متزامن على خيط الناشر: يجب ألا تحجب دوال المعالجة التنفيذ.
- تتجاهل الوحدة الرسائل التي لا تهمّها، والرسائل التي لا تستطيع فكّ ترميزها (فالوحدة المبنية على عدّاد أقدم تتخطّى ببساطة المتغيرات الجديدة).
- التسمية: `XxxRequested` تتجه *نحو* الخلفية؛ أما `XxxReady` و`Operation*` و`Icon*` فتعود.
- كل دالة معالجة تعتمد على الخلفية تتحقق أولاً من `tux_abi::Backend`. وإذا كانت الميزة غير موجودة في `Capabilities` الخاصة بها، تنشر الوحدة `Unsupported{backend, feature}` بدلاً من إجابة فارغة أو معطوبة. وتعرض الواجهة رسالة واحدة "غير مدعومة بعد" للتطبيق كله عند عدم العثور على مدير صالح.

## المرجع

| الرسالة | تُرسل من | تُعالَج بواسطة | المعنى |
|---|---|---|---|
| `UiReady` | ui | — | نافذة موجودة (إشارة دورة حياة؛ لم تعد أي خلفية تُجهّز نفسها بشكل استباقي) |
| `Unsupported{backend, feature}` | search, install, thumbnail | ui | إجابة مكتوبة: الخلفية النشطة لا يمكنها خدمة هذا الطلب؛ ولا تتبعها أي إجابة أخرى |
| `HomeRequested` | ui | search | بناء الأقسام المختارة |
| `HomeReady{sections}` | search | ui | `Section` واحد لكل قسم من أقسام الكتالوج |
| `SearchRequested{query}` | ui | search | إجراء بحث |
| `SearchResults{query, packages}` | search | ui | تُعيد `query` حتى يمكن تجاهل الإجابات القديمة |
| `DetailsRequested{name}` | ui | search | خطة + أحجام لحزمة واحدة |
| `DetailsReady{name, details, special}` | search | ui, **install** | الخطة، مع معلومات الإضافات؛ ويخزّن المثبّت الأحجام مؤقتاً |
| `ExactRequested{name}` | ui | search | البحث عن حزمة بالاسم المطابق تماماً |
| `ExactReady{package}` | search | ui | الحزمة (تفتح صفحتها) |
| `LocalPackageRequested{path}` | ui | search | بيانات وصفية للقراءة فقط لملف `.pkg.tar.*` محلي |
| `LocalPackageReady{path, package, details, error, reinstall}` | search | ui | تفاصيل الملف؛ تُعرض `error` على الصفحة، و`reinstall` = الإصدار نفسه مثبّت |
| `AddonsRequested{package}` | ui | search | سرد إضافات الحزمة |
| `AddonsReady{package, packages}` | search | ui | إضافات ببيانات مستودع/إصدار حقيقية |
| `InstalledRequested` / `InstalledReady{packages}` | ui / search | search / ui | الحزم المثبّتة صراحةً |
| `UpdatesRequested` / `UpdatesReady{updates, error}` | ui / search | search / ui | الترقيات المعلّقة |
| `DowngradeCheckRequested` | ui | search | إيجاد الحزم المثبّتة الأحدث من إصدار مستودع المزامنة |
| `DowngradeCheckReady{packages, error}` | search | ui | قائمة `DowngradeEntry`؛ وإذا كانت فارغة بلا خطأ فهذا يعني أن `-Syu` العادي آمن |
| `CoversRequested` / `CoversReady{covers}` | ui / thumbnail | thumbnail / ui | سرد أغلفة الصفحة الرئيسية (من القرص فقط) |
| `CoverImagesRequested{name}` | ui | thumbnail | تنزيل صور الغلاف البعيد الظاهر على الشاشة |
| `CoverImagesReady{name, images}` | thumbnail | ui | مسارات صوره (بعد `CoverImagesRequested`) |
| `TaxonomyRequested` / `TaxonomyReady{taxonomy}` | ui / search | search / ui | أقسام القائمة الجانبية الثلاثة دفعة واحدة (نادراً ما يُحتاج إليها) |
| `TaxonomySectionRequested{kind}` / `TaxonomySectionReady{kind, entries}` | ui / search | search / ui | اكتشاف القسم الذي فتحه المستخدم فقط |
| `TaxonomyPackagesRequested{kind, id}` / `TaxonomyPackagesReady{…}` | ui / search | search / ui | كل حزم مستودع/مجموعة/فئة واحدة |
| `IconRequested{name, size}` | ui | thumbnail | حلّ أيقونة (مرة لكل حزمة) |
| `IconReady{name, path}` / `IconFailed{name}` | thumbnail | ui | النتيجة |
| `ScreenshotsRequested{name}` | ui | thumbnail | إيجاد/تنزيل لقطات شاشة حزمة |
| `ScreenshotsReady{name, images}` | thumbnail | ui | قائمة كاملة بمسارات الصور حتى الآن (قد تتكرر أثناء التنزيل) |
| `ClearIconCache` / `IconCacheCleared{removed}` | ui / thumbnail | thumbnail / ui | زر الإعدادات |
| `EngineChanged{engine, engine_id}` | ui | search, install | اختار المستخدم محركًا في الإعدادات. الحقل `engine_id` (وهو `EngineOption::id`، مثل `direct` أو `libalpm`) هو المرجع؛ و`engine` هو التعداد القديم ذو القيمتين ويُملأ للمستقبلات الأقدم. الحقلان `#[serde(default)]`، ويستدعي المستقبِل `PackageEngine::set_engine_by_id` عندما لا يكون `engine_id` فارغًا. ابنِها بـ`Message::engine_changed(id)` |
| `InstallRequested{name}` | ui | install | `pacman -S` |
| `InstallFileRequested{path}` | ui | install | `pacman -U` على ملف حزمة محلي |
| `RemoveRequested{name, mode}` | ui | install | `pacman -R…` (راجع [Uninstall_Engine.md](Uninstall_Engine.md)) |
| `SystemUpgradeRequested` | ui | install | `pacman -Syu` |
| `SystemDowngradeRequested` | ui | install | `pacman -Syuu`، تخفيض كل حزمة محلية أحدث |
| `DowngradeRequested{packages}` | ui | install | تخفيض الحزم المحددة فقط (`pacman -S <names>`؛ ويضيف libalpm تلك الأهداف فقط) |
| `OperationStarted{op}` | install | ui | بدأت المعاملة |
| `OperationOutput{text}` | install | ui | جزء خام من المخرجات |
| `OperationProgress{fraction}` | install | ui | 0..0.98، ثم 1.0 عند النجاح |
| `OperationFinished{op, success, exit_code}` | install | ui, **search** | يتخلّص البحث من ذاكرته المؤقتة |

## إضافة رسالة

1. أضف المتغيّر إلى `Message` (متغيرات البنية أو المتغيرات الوحدوية فقط — فالوسم الداخلي لا يدعم متغيرات newtype للأنواع الأولية).
2. عالجها في `on_message` الخاص بالوحدة المستقبِلة؛ ولا يلزم تغيير أي شيء آخر.
3. إذا أضفت حقلًا إلى متغيّر موجود، امنحه `#[serde(default)]` حتى تتمكن الوحدات الأقدم من فكّ ترميزه.
