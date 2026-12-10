> ترجمة عربية لملف [DOCS/SMART_DOWNGRADES.md](../DOCS/SMART_DOWNGRADES.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# التعامل الذكي مع تخفيض الإصدارات

الملفات: `crates/tux-abi/src/message.rs`, `crates/tux-pacman/src/queries.rs`,
`crates/tux-libalpm/src/{direct,lib,libalpm/query,libalpm/transaction}.rs`,
`crates/tux-search/src/lib.rs`, `crates/tux-install/src/lib.rs`,
`crates/tux-ui/src/{state,convert,app}.rs`,
`crates/tux-ui/ui/{types,components,main}.slint`

قبل تحديث النظام، يتحقق Tux Store من وجود حزمة مثبّتة **إصدارها المحلي
أحدث من إصدارها في مستودع المزامنة الخاص بها**. فالأمر العادي
`pacman -Syu` يُبقي على هذه الحزمة ويطبع تحذيرًا، بينما `pacman -Syuu` يستبدلها
بإصدار المستودع. ويسأل المتجر المستخدم أيًّا من السلوكين يريد، أو يترك له
اختيار بعض الحزم فقط.

تغطي هذه الصفحة التدفّق كاملًا: الاكتشاف، والرسائل، والحوار، والعمليات،
والمحركان.

## الاكتشاف

النتيجة [`DowngradeEntry`](PACKAGE_MODEL.md#others) واحد لكل حزمة:

```rust
pub struct DowngradeEntry {
    pub name: String,
    pub repo: String,          // repository that still carries the older version
    pub local_version: String,
    pub repo_version: String,
}
```

تُرتَّب الإدخالات باسم الحزمة. وتُتجاهَل الحزم غير الموجودة في أي مستودع
مزامنة. وتستخدم مقارنة الإصدارات `alpm::vercmp`، فتُقارَن حقب الإصدارات
(epochs) و`pkgrel` تمامًا كما يقارنها pacman.

### المحرك المباشر

`tux_libalpm::direct::downgrades()`:

1. `tux_pacman::queries::sync_versions()` يُشغّل `pacman -Sl` واحدًا (مهلة
   15 ثانية) ويحلّل أسطر `repo name version`. و**أول** مستودع يحمل الاسم
   يفوز، تماشيًا مع ترتيب الحلّ الخاص بـ pacman نفسه.
2. `tux_pacman::localdb::read_all()` يقرأ الإصدارات المثبّتة مباشرة من
   `/var/lib/pacman/local` (دون `pacman -Q`).
3. `alpm::vercmp(local, repo) == Ordering::Greater` يختار الإدخالات.

### محرك libalpm

`tux_libalpm::libalpm::query::downgrades()` يفتح مقبض libalpm، ويمرّ على
قاعدة البيانات المحلية، ويجد كل حزمة في قواعد بيانات المزامنة بالمساعد
الموجود `sync_package()` (وأول قاعدة مزامنة تفوز)، ويطبّق اختبار `vercmp`
نفسه. ويأتي `repo` من قاعدة بيانات حزمة المزامنة.

### الموزّع

`tux_libalpm::downgrades()` يختار `direct::downgrades()` أو
`libalpm::downgrades()` بحسب المحرك النشط، تمامًا كما في `updates()` و
`search()`. والاكتشاف للقراءة فقط ولا يمسّ النظام أبدًا.

## تدفّق الرسائل

لا تبدأ الواجهة تحديثًا قبل انتهاء هذا الفحص.

```
UI                       search                         install
 │ DowngradeCheckRequested │                              │
 ├────────────────────────►│  worker thread               │
 │                         │  tux_libalpm::downgrades()   │
 │ DowngradeCheckReady     │                              │
 │◄────────────────────────┤                              │
 │                                                         │
 │ no candidates / error → SystemUpgradeRequested ────────►│
 │ Continue             → SystemUpgradeRequested ────────►│
 │ Downgrade all        → SystemDowngradeRequested ──────►│
 │ Downgrade selected   → DowngradeRequested{packages} ──►│
 │                         │                              │
 │◄──────────────────────── OperationStarted/Output/... ───┤
```

تُرسَل `DowngradeCheckReady { packages, error }` حتى عند فشل الاكتشاف؛
ويحمل `error` السبب و`packages` فارغة.

يعمل `SearchModule::downgrades()` على خيط عامل قصير العمر كي لا يحجب معالج
الناقل (bus). و`InstallModule` يقبل طلبات التحديث الثلاثة ويحوّلها إلى قيم
`Operation`.

## تدفّق الواجهة

`State::upgrade_all()` (زر *تحديث الكل*) لا ينشر `SystemUpgradeRequested`
مباشرة:

1. يرفض العمل أثناء نشاط عملية أخرى أو وجود فحص قيد التنفيذ
   (`downgrade_check_pending`).
2. يضبط حالة التحديثات إلى `Checking installed packages…` وينشر
   `DowngradeCheckRequested`.
3. `State::on_downgrade_check()` يعالج الجواب:
   - **بلا خطأ وبلا حزم** — يبدأ `SystemUpgradeRequested` فورًا؛ فلا شيء
     يُسأل عنه.
   - **خطأ** — يسجّل الفشل، ويعرض الرسالة في حالة التحديثات، ثم يبدأ
     `SystemUpgradeRequested` على أي حال. فالاكتشاف بأفضل جهد ويجب ألا يحجب
     التحديثات أبدًا.
   - **حزم** — يملأ `downgrade_rows`، ويُعلّم كل صف بأنه مُحدَّد، ويعيد
     `downgrade_selecting` إلى `false`، ويضبط `downgrade_selected_count`،
     ويفتح الحوار.

يعرض `main.slint` المعرّفات `downgrade-open` و`downgrade-selecting` و
`downgrade-packages` و`downgrade-selected-count`؛ و`app.rs` يمرّر
استدعاءات الحوار الخمسة إلى طرق `State` المناسبة.

يملك `DowngradeDialog` (في `components/downgrade_dialog.slint`، ويُنشأ من `main.slint`)
عرضين:

| العرض | المحتوى |
|---|---|
| choice | ثلاثة خيارات بلغة بسيطة: الإبقاء على الإصدارات الأحدث والتحديث بشكل طبيعي، أو تخفيض كل الحزم، أو اختيار الحزم |
| selecting | قائمة مربّعات اختيار قابلة للتمرير بصفوف `UiDowngrade`، يعرض كل منها الاسم وإصداري `local → repo` والمستودع |

استدعاءات الرجوع وتأثيرها:

| استدعاء الرجوع | طريقة Rust | النتيجة |
|---|---|---|
| `continue-clicked` | `downgrade_continue()` | يغلق الحوار، `SystemUpgradeRequested` |
| `all-clicked` | `downgrade_all()` | يغلق الحوار، `SystemDowngradeRequested` |
| `select-clicked` | يضبط `downgrade_selecting = true` | يُظهر قائمة مربّعات الاختيار |
| `toggle(i)` | `downgrade_toggle(i)` | يقلّب صفًّا واحدًا ويحدّث عدد المختار |
| `selected-clicked` | `downgrade_selected()` | يغلق الحوار، `DowngradeRequested { packages }` |
| `cancel-clicked` | `downgrade_cancel()` | يغلق الحوار، ويمسح حالة التحديثات، ولا يبدأ شيئًا |

كل الصفوف تبدأ مُحدَّدة. ويبقى زر *تخفيض المحدد* معطَّلًا ما دام العدد
صفرًا. وتُقرأ الأسماء المختارة من متجه `downgrade_checked` في جهة Rust،
الذي يُطابق صفوف `downgrade_rows` بالفهرس نفسه، فلا تُقرأ القائمة من Slint
مرة أخرى.

`UiDowngrade` هو نظير Slint لـ `DowngradeEntry` مضافًا إليه `checked`:

```slint
UiDowngrade { name, repo, local-version, repo-version, checked }
```

## العمليات

| العملية | المحرك المباشر | محرك libalpm |
|---|---|---|
| `SystemUpgrade` | `pacman -Syu --noconfirm --color=never` | `sync_sysupgrade(false)` |
| `SystemDowngrade` | `pacman -Syuu --noconfirm --color=never` | `sync_sysupgrade(true)` |
| `Downgrade { packages }` | `pacman -S --noconfirm --color=never -- <names>` | إضافة حزم المزامنة المختارة فقط إلى المعاملة |

الحالة المُختارة تستخدم عن قصد أهدافًا صريحة بدل `-Syuu`، كي تحتفظ الحزم
التي لم يُعلّمها المستخدم بإصداراتها الأحدث. ولا يزال الأمر المباشر يحلّ
التبعيات بشكل طبيعي؛ ومعاملة libalpm تفعل الشيء نفسه عبر `trans_prepare()`
بعد إضافة حزم المزامنة المختارة.

يتم التحقق في `tux-install` قبل بدء أي معاملة:

- يجب ألا تكون `Downgrade { packages }` فارغة، ويجب أن يجتاز كل اسم
  `is_valid_package_name`.
- يكرّر libalpm فحص القائمة الفارغة ويُبلّغ عن حزمة مستودع مفقودة بالاسم.

يشغّل المحرك المباشر العمليات الثلاث كلها بنمط التقدّم `Upgrade`، فتشارك
المحلّل الحالي (الذي يتعرّف أصلًا على أسطر `downgrading <pkg>` في pacman).
أما libalpm فيستخدم استدعاء التقدّم الخاص به. وعند نجاح العملية تطلب الواجهة
قائمة التحديثات مجددًا وتُنعش تبويب المثبّتة إن كان مفتوحًا، كما في
`-Syu` العادي.

## سلوك الفشل والسلامة

- الفشل في الاكتشاف يُسجَّل ويستمر التحديث كـ `-Syu`.
- لا يمكن أن تعمل أكثر من معاملة مرة واحدة؛ وعلم الانشغال الحالي في
  المُثبّت يرفض الطلب الثاني.
- فحص الواجهة الجاري يتجاهل ضغطة *تحديث الكل* أخرى.
- إلغاء الحوار لا يغيّر النظام.
- الاختيار الفارغ لا يفعل شيئًا (الزر معطَّل وطريقة Rust تعود مبكرًا).
- الاكتشاف نفسه للقراءة فقط.

## الاختبارات

- `crates/tux-pacman/src/queries.rs` —
  `sync_versions_parse_keeps_first_repository` يتحقق من محلّل `-Sl` وقاعدة
  المستودع الأول.
- تُختبر مقارنة الإصدارات ومسارات المحرك عبر بناء `cargo test --workspace`
  المعتاد؛ أما استعلامات قاعدة البيانات المعتمدة على الجهاز فهي للقراءة فقط
  ولا تملك fixture.

راجع [MESSAGE_BUS.md](MESSAGE_BUS.md) و[PACMAN_MANAGER.md](PACMAN_MANAGER.md)
و[INSTALL_MANAGER.md](INSTALL_MANAGER.md) و[UI_LAYER.md](UI_LAYER.md)
للتعرّف على الآليات المحيطة.
