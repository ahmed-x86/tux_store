> ترجمة عربية لملف [DOCS/SCREENSHOTS.md](../DOCS/SCREENSHOTS.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# لقطات الشاشة (منذ 0.9.0)

الملفات: `data/pacman/screenshots/`, `crates/tux-thumbnail/src/screenshots.rs`, `ScreenshotGallery` في `crates/tux-ui/ui/components/screenshot_gallery.slint`، و`ScreenshotViewer` في `crates/tux-ui/ui/components/screenshot_viewer.slint`، و`tools/fetch_screenshots.py`

تعرض صفحة الحزمة منزلق **لقطات الشاشة** بين بطاقة «ما الذي ستنزّله» وبطاقة التبعيات. له سهمان دائريان (كما في Google Play)، وشريط قابل للسحب، ومنزلق أفقي أسفله. يُخفى القسم عندما لا تملك الحزمة لقطات شاشة.

يتحوّل المؤشر إلى يد فوق الصورة المصغّرة، والنقر عليها يفتح عارضًا بملء النافذة (`ScreenshotViewer`، في `components/screenshot_viewer.slint`): تُطابق الصورة حجم النافذة ولا تُكبَّر فوق 100 % في البداية.

| الإجراء | الطريقة |
|---|---|
| الإغلاق | زر **⟨ رجوع**، أو نقرة على المنطقة الداكنة خارج الصورة، أو `Esc` (وعند التكبير يعيد `Esc` ضبط التكبير أولًا) |
| الصورة السابقة / التالية | السهمان الدائريان عند أقصى اليسار / اليمين، أو `←` `→`، أو `A` `D`، أو `H` `L` من Vim |
| التكبير | عجلة الفأرة (حول المؤشر)، أو زرا `−` / `+`، أو المفاتيح `-` `+` `0` (إعادة الضبط)؛ حتى 5 أضعاف |
| تحريك صورة مكبَّرة | اسحبها، أو استخدم الأسهم / `WASD` / `HJKL` |

أثناء التكبير يُعطّل الانتقال إلى صورة أخرى (تختفي الأسهم وتحرّك المفاتيح الصورة بدلًا من ذلك). والنقر على الصورة نفسها لا يفعل شيئًا.

## تخطيط المجلد

```
data/pacman/screenshots/
└── <package-name>/              exactly the pacman package name
    ├── <package-name>.json      manifest (always)
    ├── <package-name>-1.png     numbered pictures (optional)
    ├── <package-name>-2.png
    └── …
```

تُرقَّم الصور من 1 دون حشو بأصفار (`brave-browser-1.png … brave-browser-10.png`)، بصيغة `.png` أو `.jpg` أو `.jpeg`. تُفرز رقميًا (2 قبل 10).

يمكن للمستخدم إضافة حزم أو تجاوزها في `~/.config/tux-store/screenshots/<package>/…` (بالتخطيط ذاته)؛ ويُفحص هذا المكان أولًا.

## ملف الوصف (manifest)

```json
{ "package": "firefox", "flathub": "https://flathub.org/en/apps/org.mozilla.firefox", "count": 8 }
```

| المفتاح | المعنى |
|---|---|
| `package` | اسم الحزمة؛ يجب أن يساوي اسم المجلد وإلا تُهمَل الملف |
| `flathub` | اختياري: معرّف تطبيق Flathub (`org.mozilla.firefox`) **أو** رابطه `flathub.org` |
| `count` | اختياري: عدد الصور المأخوذة من Flathub (من 1 إلى 12، الافتراضي 8) |

## طريقتان لتوفير الصور

1. **صور بجانب JSON.** إذا وُجدت ملفات `<package>-N.png` تُستخدم ولا تُمسّ الشبكة أبدًا.
2. **رابط Flathub في JSON بلا صور.** عند أول عرض، ينزّل المتجر لقطات الشاشة ويسميها `<package>-1.png`، `<package>-2.png`، … ويحتفظ بها في `~/.cache/tux-store/screenshots/<package>/`. العروض اللاحقة فورية وبلا اتصال. وزر *مسح المخزن* في الإعدادات يزيلها (وتعود في العرض التالي). تظهر الصور واحدة تلو الأخرى أثناء التنزيل.

لتحويل الوضع 2 إلى الوضع 1 بشكل دائم (شحن الصور مع المتجر)، نفّذ على جهاز متصل بالإنترنت:

```bash
python3 tools/fetch_screenshots.py            # every folder with a "flathub" key and no pictures
python3 tools/fetch_screenshots.py firefox    # just one
python3 tools/fetch_screenshots.py --force    # download again
```

## السلوك وقت التشغيل

```
UI opens a package page ─ ScreenshotsRequested{name} ─► thumbnail module (thread "thumb-shots")
   local pictures?  ─► ScreenshotsReady{name, images}
   cache complete?  ─► ScreenshotsReady
   else Flathub     ─► GET https://flathub.org/api/v2/appstream/<id>
                       choose the widest size ≤ 1600 px per screenshot
                       download each (curl, 20 s, 8 MiB cap) ─► ScreenshotsReady after every picture
```

- لا تُتبع إلا روابط `https://` على مضيفات `flathub.org`؛ وتخضع الأسماء والمعرّفات لقائمة سماح.
- لا يُحفظ إلا بيانات PNG/JPEG حقيقية (التحقق بالبايتات السحرية)؛ والامتداد هو الامتداد الحقيقي.
- يُتذكّر أن «لا يوجد شيء في Flathub» مدة 7 أيام (علامة `.none`)؛ أما فشل الشبكة فلا يُتذكّر.
- تحمل `ScreenshotsReady` دائمًا **القائمة الكاملة حتى تلك اللحظة**؛ والواجهة تستبدل نموذجها. وتُهمَل الإجابات الخاصة بحزمة غادرها المستخدم فعلًا.
- السكربتات (حزم الإضافات) ليس لها قسم لقطات شاشة.

## بلا جلب مسبق

لا تُحمّل لقطات الشاشة **إلا لصفحة الحزمة المعروضة** (ولصفحة إضافتها). لا يُنزَّل شيء في الخلفية بعد تحميل الرئيسية؛ وقد أُزيلت رسالة `ScreenshotsPrefetch` ومفتاح `TUX_NO_PREFETCH` في 0.9.1. راجع [LAZY_LOADING.md](LAZY_LOADING.md).

## إضافة حزمة

1. `mkdir data/pacman/screenshots/<package>`
2. أنشئ `<package>.json` بالمفتاح `"package"`، ولوضع Flathub المفتاح `"flathub"` (ابحث عن المعرّف في رابط التطبيق على flathub.org).
3. أو ضع `<package>-1.png`… بجانبه.
4. **لا حاجة** لإعادة البناء من أجل البيانات؛ فـ `make install` ينسخ `data/` إلى `/usr/share/tux-store/`.

الأمثلة المرفقة: نحو 26 حزمة في وضع Flathub (كل متصفحات الصفحة الرئيسية وغيرها)، إضافة إلى `fastfetch` و`htop` و`neovim` مع صور نائبة محلية تُظهر المنزلق دون اتصال. استبدل الصور النائبة بلقطات حقيقية (بالأسماء ذاتها) أو شغّل أداة الجلب بعد تحويل JSON خاصتها إلى مفتاح `flathub`.

## لقطات الشاشة لسكربتات الإضافات (0.10.0)

تستخدم الإضافات **الكود نفسه** الذي تستخدمه الحزم. اختر إحدى الطرق:

1. **ملفات في مجلد لقطات الشاشة** — ضع `data/pacman/screenshots/<script-id>/…png` (أو في `~/.local/share/tux-store/screenshots/<script-id>/`). تُكتشف `<script-id>-1.png` و`-2.png`… تلقائيًا؛ أو اذكر أي أسماء في JSON (الطريقة 2).
2. **أسماء في JSON** — قائمة `screenshots`؛ كل `file` مجرد اسم ملف، يُبحث عنه **بجانب JSON**، ثم في `screenshots/<script-id>/`:

```json
"screenshots": [ { "file": "one.png" }, { "file": "two.jpg" } ]
```

3. **رابط خام** — `{ "url": "https://raw.githubusercontent.com/me/repo/main/shot.png" }` (https على مضيف موثوق؛ يُنزَّل مرة واحدة ويُخزَّن؛ يمكن مزجه مع مدخلات `file` مع الحفاظ على الترتيب).
4. **Flathub** — `{ "flathub": "org.mozilla.firefox" }` (معرّف التطبيق أو رابط flathub.org): لقطات التطبيق على Flathub، كما في الحزم. يجب أن يكون المدخل الوحيد.

الحد الأقصى 12 مدخلًا؛ ويجب أن تكون الملفات PNG/JPEG حقيقية، ≤ 8 MiB. ويحذّر `tux-store --check-script` من غياب `file`.
