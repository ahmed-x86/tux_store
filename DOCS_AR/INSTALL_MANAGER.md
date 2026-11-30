> ترجمة عربية لملف [DOCS/INSTALL_MANAGER.md](../DOCS/INSTALL_MANAGER.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# مدير التثبيت (`tux-install`)

الملفات: `crates/tux-install/src/{lib,stream}.rs`, `crates/tux-pacman/src/progress.rs`

`tux-install` هو الوحدة الوحيدة التي **تُغيّر النظام**. تشغّل `pacman -S`
و`pacman -R…` و`pacman -Syu` و`pacman -Syuu` وتخفيض إصدار الحزم المحددة،
وتبثّ مخرجاتها الخام، وتشتقّ نسبة تقدّم رتيبة.

## الرسائل

تعالج `InstallRequested` و`RemoveRequested` و`SystemUpgradeRequested`
و`SystemDowngradeRequested` و`DowngradeRequested{packages}` و
`InstallFileRequested{path}` (`pacman -U --noconfirm --color=never -- <path>`،
عبر pkexec + سكربت + ProgressTracker، مع `Operation::InstallFile{path}`
بتقدّم بنمط `Upgrade`)، وتترصّد أيضًا `DetailsReady`. وتُصدر `OperationStarted`
و`OperationOutput` و`OperationProgress` و`OperationFinished`.

تُقابل طلبات التحديث العمليات كما يلي:

| الرسالة | العملية | الأمر المباشر | Libalpm |
|---|---|---|---|
| `SystemUpgradeRequested` | `SystemUpgrade` | `pacman -Syu` | `sync_sysupgrade(false)` |
| `SystemDowngradeRequested` | `SystemDowngrade` | `pacman -Syuu` | `sync_sysupgrade(true)` |
| `DowngradeRequested{packages}` | `Downgrade { packages }` | `pacman -S -- <names>` | إضافة حزم المزامنة تلك فقط |

الواجهة لا ترسل هذه إلا بعد `DowngradeCheckReady`؛ انظر
[SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).

```
OperationStarted
OperationOutput …            × many
OperationProgress 0.05 … 0.96
OperationOutput …            hooks etc.
OperationProgress 1.0        only on exit code 0
OperationFinished{success, exit_code}
```

## الرفع والطرف الافتراضي

```
root:      script -qec "env LC_ALL=C pacman … " /dev/null
otherwise: pkexec script -qec "env LC_ALL=C pacman … " /dev/null
```

- **`pkexec`** يُظهر حوار Polkit الأصلي؛ والتطبيق لا يتعامل مع بيانات الدخول
  أبدًا.
- **`script`** يمنح pacman طرفًا افتراضيًا (pty). فبدون tty تُخزِّن glibc
  المخرجات في مخزن مؤقت حتى النهاية، فتصل كل المخرجات في اللحظة الأخيرة.
  ويبقى أنبوب الإدخال الخاص بها مفتوحًا (دون كتابة عليه) كي لا يرى `script`
  إشارة نهاية الملف (EOF) فيُفكَّك الـ pty.
- **`env LC_ALL=C`** تُطبَّق *داخل* الأمر المرفوع لأن `pkexec` يعيد ضبط
  البيئة؛ فمحلّل التقدّم يعتمد على العبارات الإنجليزية.
- `--noconfirm` إلزامي (لا يستطيع التطبيق الإجابة عن الأسئلة؛ وصفحة التفاصيل
  هي خطوة التأكيد). و`--color=never` يمنع رموز الألوان من الوصول إلى المحلّل.
  والهدف يُمرَّر دائمًا بعد `--`.
- جميع الوسائط مُقتبَسة بـ shell، وتُفحص الأسماء أولًا بـ
  `is_valid_package_name`. ويجب ألا تكون قائمة `Downgrade { packages }`
  فارغة، ويجب أن يجتاز كل اسم الفحص نفسه؛ ويكرّر libalpm فحص القائمة الفارغة.
  ويُعاد التحقق من `InstallFile { path }` (مسار مطلق، وملف عادي موجود،
  ولاحقة `.pkg.tar.*` مسموحة، وبلا أحرف تحكّم) رغم أن مساره مُقتبَس بـ shell؛
  ويمرّ دائمًا عبر مسار `pacman -U` المباشر، ولا يمرّ أبدًا عبر مساعد libalpm.

لا تعمل إلا معاملة واحدة في الوقت نفسه (`busy` flag)؛ ويُرفض الطلب الثاني
بـ `OperationFinished{success:false}` وسطر مخرجات يشرح السبب. ويُزال العلم
*قبل* نشر `OperationFinished` كي تتمكّن الواجهة من بدء العملية التالية فورًا.

## من أين تأتي الأحجام

عند مرور `DetailsReady`، يخزّن المُثبّت `{package → installed size}` للهدف
ولكل تبعية **غير مثبّتة بعد** (مع الاحتفاظ بآخر 16 خطة). وفي
`InstallRequested` تُرجّح هذه الخريطة مرحلة التنزيل. ولا تحتاج الواجهة أبدًا
إلى تمرير الأحجام بنفسها. أما الإزالة وترقية النظام وعمليتا تخفيض الإصدار
فلا تملك خريطة وتستخدم عدّادات بدلًا منها.

## مسار المخرجات (`pump` + `stream.rs`)

1. `Utf8Stream` يعيد تجميع الأحرف المقسّمة عبر حدود `read()`.
2. النص الكامل يخرج كما هو باسم `OperationOutput`.
3. بالنسبة لـ stdout، يقطع `LineSplitter` عند `\n` **و** `\r` (فإن pacman يعيد
   رسم أشرطة التقدّم بـ `\r`)، ويُرسَل كل سطر إلى `ProgressTracker`. أمّا
   stderr فيُمرَّر فقط.

## `ProgressTracker`

يتتبّع المتتبّع مراحل pacman الحقيقية، وبترتيبها:

| المرحلة | النطاق | الإشارة |
|---|---|---|
| حلّ / تعارضات | 0 – 5 % | `resolving dependencies`, `looking for conflicting packages` |
| تنزيل | 5 – 50 % | أشرطة نسب مئوية، مُرجَّحة بحجم المثبّت (أو بأوزان متساوية من `Packages (N)` عند عدم معرفة الأحجام، كما في ترقية النظام) |
| تحقّق | 50 – 70 % | `checking keys`, `package integrity`, `loading package files`, `file conflicts`, `disk space`, `processing package changes` |
| تثبيت | 70 – 96 % | `(n/m) installing\|upgrading\|reinstalling\|downgrading <pkg>` ← `(n-1)/m` |
| خطافات | 96 % | `running post-transaction hooks` |

تستخدم الإزالة `checking dependencies` (15 %) و`(n/m) removing` (30 – 90 %)
والخطافات (92 %).

الخصائص:

- **رتيب (Monotonic).** الأرضيات لا تنخفض، ورصيد التنزيل لا ينقص، وعدّادات
  الخطوات لا تتراجع.
- **محدود بـ 98 %.** يشغّل pacman الخطافات (مخزن الأيقونات، `mkinitcpio` …)
  بعد آخر سطر "installing"؛ والخروج الفعلي وحده قد يُنتج `1.0`.
- يُطابق اسم ملف الحزمة حزمةً معروفة بـ **أطول** اسم يُسبق به (`name-` أو
  مطابقة تامة)، لأن الأسماء والإصدارات كلاهما يحتوي شرطات. وتُتجاهل أشرطة
  مزامنة قواعد البيانات أثناء `-Syu` لأن رصيد التنزيل لا يبدأ إلا بعد سطر
  `Packages (N)`.
- تُزال رموز التتبّر (escape sequences) قبل المطابقة.

## الحدود

- لا إلغاء ولا إعادة محاولة ولا استئناف: تُبلَّغ عن المعاملة الفاشلة ويجب
  بدؤها من جديد.
- `pkexec` يحتاج وكيل Polkit قيد التشغيل؛ وإن لم يكن هناك وكيل، تظهر رسالته
  في الطرفية وتفشل العملية.
