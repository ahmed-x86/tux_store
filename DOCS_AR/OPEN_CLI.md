# Open CLI (`-open-page` وأوامر الإعدادات)

`tux-store -open-page` يفتح شاشة محددة من المتجر عند بدء التشغيل. هو رابط عميق
(deep link) وليس واجهة سطر أوامر ثانية: النافذة العادية تُفتح كما هي، وكل طلب
يمر عبر نفس دوال `State` وقدرات ناقل الرسائل التي تمر بها نقرة الفأرة. والملف
نفسه يوثّق **أوامر الإعدادات بلا واجهة** (`--settings`، `--set`، …)، التي لا
تفتح نافذة إطلاقًا.

```bash
tux-store -open-page search "firefox"
```

اسم الصفحة لا يفرّق بين الحروف الكبيرة والصغيرة، وتُعامل `_` والمسافات مثل `-`
(`package_details` و`Package Details` و`package-details` كلها تعمل).

## الصفحات

| الأمر | ما يفتحه |
|---|---|
| `tux-store -open-page home` | الرئيسية، مع تفريغ مربع البحث |
| `tux-store -open-page search "firefox"` | شبكة نتائج البحث عن `firefox` |
| `tux-store -open-page package firefox` | صفحة حزمة Firefox |
| `tux-store -open-page addon nvidia-drivers-id-1` | صفحة حزمة إضافة واحدة، بالمعرّف أو العنوان |
| `tux-store -open-page package-addons firefox` | صفحة Firefox، ثم **كل إضافاتها** |
| `tux-store -open-page categories` | قائمة التصنيفات |
| `tux-store -open-page category artcraft` | حزم تصنيف **ArtCraft** |
| `tux-store -open-page groups` | قائمة المجموعات |
| `tux-store -open-page group gnome` | حزم مجموعة `gnome` |
| `tux-store -open-page repos` | قائمة المستودعات |
| `tux-store -open-page repo core` | حزم مستودع `core` |
| `tux-store -open-page updates` | تبويب التحديثات، مع فحص جديد |
| `tux-store -open-page installed` | تبويب المثبّت، مع قائمة جديدة |
| `tux-store -open-page settings` | الإعدادات، بكل الأقسام |
| `tux-store -open-page settings engine` | الإعدادات، مع عرض قسم المحرك فقط |
| `tux-store -open-page second-settings` | الإعدادات ← إعدادات مدير الحزم الثانوي |
| `tux-store -open-page second-settings flatpak` | صفحة إعدادات Flatpak |

`package-addons` هي الشاشة التي تصل إليها من **Add-ons ← View all** في صفحة
حزمة. و`addon` هي صفحة حزمة إضافة تفاعلية (سكربت)، وليست الإضافات المرتبطة
بحزمة توزيعة.

## الأسماء والمطابقة

- **الحزم** تستخدم اسمها الحقيقي (`firefox`، `base-devel`).
- **الإضافات** تُطابَق بمعرّف السكربت أولًا (`nvidia-drivers-id-1`)، ثم بالعنوان،
  ثم ببادئة المعرّف، وأخيرًا بجزء من العنوان.
- **التصنيفات والمجموعات والمستودعات** تُطابَق بالمعرّف أولًا، ثم بالعنوان، ثم
  بالبادئات والأجزاء. والمطابقة لا تفرّق بين الحروف الكبيرة والصغيرة.
- **عائلة مجموعة** (مثل GNOME) تُوسَّع قبل فتح مجموعتها الأساسية، لذلك
  `group gnome` يعرض الحزم بدل مجرد فتح القائمة.
- يُفتح صف التصنيف/المستودع/المجموعة **بعد** وصول قسم التصنيف الخاص به. وحتى ذلك
  الحين تظهر صفحة القائمة العادية بحالة التحميل.

## أقسام الإعدادات

`settings` يقبل قسمًا اختياريًا واحدًا:

| القسم | ما يعرضه |
|---|---|
| `appearance` / `theme` | السمة وتقليل الحركة |
| `engine` | مبدّل المحرك ورسالة الخلفية |
| `storage` / `cache` | صف كاش الأيقونات |
| `about` | بطاقة الإصدار |
| `second` | **قائمة** مديري الحزم الثانويين (مثل `second-settings`) |

بدون قسم، تُعرض كل الأقسام. ومعرّف أو اسم مدير ثانوي مُضمَّن (`flatpak`،
`snap`، …) يفتح صفحة ذلك المدير مباشرة.

## تغيير الإعدادات بدون النافذة

تعيش الإعدادات في `~/.config/tux-store/config.json` (أو
`$XDG_CONFIG_HOME/tux-store/config.json`) ويمكن قراءتها أو تغييرها بدون تشغيل
الواجهة الرسومية:

| الأمر | ما يفعله |
|---|---|
| `tux-store --settings` | يطبع السمة، وتقليل الحركة، والمحرك المحفوظ/النشط، وحجم الكاش |
| `tux-store --settings --json` | نفس المخرجات بصيغة JSON (مفاتيح ثابتة، للسكربتات) |
| `tux-store --get theme` | يطبع قيمة واحدة |
| `tux-store --set theme dark` | السمة الداكنة |
| `tux-store --set theme light` | السمة الفاتحة |
| `tux-store --set reduce-motion on` | يجمع الحركات ويوقف شريط الغلاف الدوّار |
| `tux-store --set reduce-motion off` | حركات عادية |
| `tux-store --set engine auto` | يمسح المحرك المحفوظ؛ والكشف يتم عند كل تشغيل |
| `tux-store --set engine direct` | يحفظ معرّف محرك من `--settings` (أو عنوانه) |
| `tux-store --clear-cache` | يحذف `~/.cache/tux-store` (الأيقونات والأغلفة ولقطات الشاشة) |
| `tux-store --reset-settings` | يعيد `dark`، والحركة متوقفة، والمحرك auto |

`--get` يقبل `theme` و`dark` و`reduce-motion` و`engine` و`file` و`cache-dir`.
و`--set` يقبل `theme` و`reduce-motion` و`engine`؛ وتعمل `_` والمسافات مكان
الشرطة (`--set reduce_motion on`)، والشرطة الواحدة أو المزدوجة في البداية
متكافئتان (`-set`).

تُفحص معرّفات المحركات مقابل المحركات التي يقدّمها هذا البناء والموجودة على
الجهاز — نفس القائمة التي تعرضها صفحة الإعدادات. ويُرفض أي معرّف غير معروف
وتُطبع المعرّفات المتاحة، فلا يمكن أن يشير الملف أبدًا إلى محرك يقع عليه التراجع
بصمت. و`--get engine` يطبع القيمة المحفوظة، أو `auto` عند عدم حفظ شيء.

تنتهي هذه الأوامر فورًا ولا تفتح النافذة أبدًا. وهي تعمل قبل تحميل
`libtux_*.so`، لذلك تعمل عبر SSH أو بدون شاشة. النافذة **العاملة** تقرأ الملف
عند بدء التشغيل فقط: أعد تشغيلها لرؤية سمة أو إعداد حركة أو محرك جديد. ومسح
الكاش يعمل أيضًا والنافذة مفتوحة، لكن إغلاقها أولًا أكثر أمانًا.

## الأسماء البديلة

المحلّل يقبل الكتابات الشائعة والأخطاء الإملائية السهلة:

| الصفحة | الأسماء البديلة |
|---|---|
| `search` | `find` |
| `package` | `pkg`، `details`، `package-details`، `package-detelis`، `packge-details`، `packge-detelis` |
| `addon` | `add-on`، `script`، `addon-package`، `add-on-package` |
| `package-addons` | `addons`، `add-ons`، `package-addon`، `pkg-addons` |
| `categories` | `cats`، `category-list` |
| `category` | `categorie` |
| `groups` | `group-list` |
| `group` | `groupe` |
| `repos` | `repositories`، `repository-list` |
| `repo` | `repository` |
| `updates` | `update` |
| `installed` | `install` |
| `settings` | `setting`، `preferences` |
| `second-settings` | `second-package-managers`، `managers` |

## السلوك والأخطاء

- يُقرأ الأمر مرة واحدة، مباشرة بعد `State::startup()`. أي صفحة غير معروفة أو
  وسيط ناقص أو صف غير مطابق يُسجَّل (`TUX_LOG=info` أو `warn`) وتبقى النافذة على
  الصفحة التي أمكن الوصول إليها.
- الروابط العميقة الجديدة لا تتجاوز الفحوصات العادية: الخلفية التي لا تستطيع
  سرد التصنيفات أو التفاصيل أو الإضافات تعرض نفس رسالة عدم الدعم التي تعرضها
  النقرة. والحزم المخفية تبقى مخفية.
- الروابط العميقة القديمة ما زالت تعمل: `tux-store openpackage NAME`،
  و`tux-store openpkgfile PATH`، ومسار حزمة محلي مباشر.
- `tux-store --help` يطبع قائمة الصفحات المختصرة؛ وهذا الملف هو المرجع الكامل.
- تستمر العملية بعد فتح الصفحة (لأنها واجهة رسومية)؛ أغلق النافذة للخروج.

## التنفيذ

- `crates/tux-ui/src/app.rs` يتعرّف على `-open-page` / `--open-page` /
  `open-page` كأول وسيط ويمرّر الباقي إلى `crate::cli::apply`.
- `crates/tux-ui/src/cli.rs` يحلّل أسماء الصفحات والأسماء البديلة، ثم يستدعي
  دوال `State` العامة (`open_search_page`، `open_browse_target`،
  `open_settings_page`، `open_addon_page`، `open_package_addons_page`، …).
- `State::open_browse_target` يحتفظ بهدف `pending_browse` حتى يصل جواب التصنيف؛
  و`State::open_package_addons_page` يحتفظ بحزمة `pending_addons` حتى تصبح
  صفحتها الحالية. وأي تنقّل يدوي يمسح الاثنين.
- ترشيح الإعدادات هو `MainWindow.settings-section` ← `SettingsView.section`؛
  وصف الإعدادات في القائمة نفسها يعيده إلى `""`.
- `crates/tux-store/src/settings_cli.rs` ينفّذ `--settings` و`--get` و`--set`
  و`--clear-cache` و`--reset-settings` قبل تحميل أي وحدة. وصيغة الملف مشتركة مع
  الواجهة عبر `crates/tux-abi/src/config.rs`؛ و`crates/tux-ui/src/config.rs`
  يعيد تصديرها فقط.
