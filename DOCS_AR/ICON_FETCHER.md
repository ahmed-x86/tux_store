> ترجمة عربية لملف [DOCS/ICON_FETCHER.md](../DOCS/ICON_FETCHER.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# الصور المصغّرة (`tux-thumbnail`)

الملفات: `crates/tux-thumbnail/src/{lib,resolver,names,themes}.rs`

يحلّ ملف أيقونة واحدًا لكل اسم حزمة، ويسرد صور أغلفة الصفحة الرئيسية. صُمّم كي لا تنتظر الحالة المعتادة (أيقونة موجودة سلفًا على القرص) وراء طلب شبكة بطيء أبدًا.

## الرسائل

يعالج `IconRequested` و`CoversRequested` و`CoverImagesRequested` و`ScreenshotsRequested` و`ClearIconCache`.
ويُصدر `IconReady{name, path}` و`IconFailed{name}` و`CoversReady` و`CoverImagesReady` و`ScreenshotsReady` و`IconCacheCleared`.

لا يُسخَّن شيء عند بدء التشغيل: لم تعد `UiReady` تُعالَج هنا. لا تُحلّ الأيقونات إلا عندما تُخبر الواجهة بوجود بطاقة على الشاشة، ولا تُجلب لقطات الشاشة إلا عند فتح صفحة حزمة، ولا تُجلب صور الغلاف البعيد إلا عند عرض ذلك الغلاف. راجع [LAZY_LOADING.md](LAZY_LOADING.md).

تحمل `IconReady` **مسار ملف** (ملف مخزن، أو ملف مرفق، أو ملف من سمة النظام)؛ والواجهة هي من يحمّله. لا يُنسخ شيء ولا يُعاد ترميزه.

## مرحلتان

```
IconRequested ──► coalesce (one job per name) ──► stage 1: "thumb-local" (1 thread)
                                                     │ active system theme?   ─► IconReady
                                                     │ bundled icon?          ─► IconReady
                                                     │ hicolor / pixmaps?     ─► IconReady
                                                     │ downloaded (disk cache)? ─► IconReady
                                                     │ fresh negative marker? ─► IconFailed
                                                     └ otherwise ─► stage 2: "thumb-net-0..7"
                                                                      one HTTP request ─► IconReady / IconFailed
```

المرحلة الأولى خيط واحد لا يمسّ الشبكة أبدًا، لذا لا تتأخر الإصابات المحلية بسبب تنزيل متعثر. والمرحلة الثانية مجموعة من 8 عمّال؛ كل تنزيل يشغّل `curl` الخاص بالنظام (مهلة 6 ثوانٍ، سقف 2 MiB، HTTPS فقط). لا تُرتبط أي مكتبة TLS بالوحدة — فالربط الساكن لـ `ring` هو ما جعل `libtux_thumbnail.so` يفشل في التحميل (`undefined symbol: ring_core_…`) في بناءات makepkg المفعّلة بـ LTO.

تُهمَل الأسماء التي تفشل في `is_valid_package_name`، وهو ما يجعل التنقل في المسارات داخل أسماء ملفات المخزن مستحيلًا أيضًا.

## الأسماء المرشحة — `names::candidates(app)`

مرتّبة ومُزال منها التكرار، الأكثر احتمالًا أولًا:

1. اسم مستعار للاسم الخام (`neovim → nvim`, `libreoffice-fresh → libreoffice-main`, `obs-studio → com.obsproject.Studio`, `telegram-desktop → telegram`, …)
2. الاسم الخام
3. الاسم المُطهَّر (يُزيل `-git -bin -aur -patch -full -stable` تكرارًا)
4. اسم مستعار للاسم المُطهَّر
5. تقصيص تدريجي للبادئات قبل الشرطة (`foo-bar-baz → foo-bar → foo`)
6. تلميحات يدوية (`yt-dlp → youtube-dl, youtube`, `htop`, `fastfetch`, `kitty`)

لا يُطلب عبر الشبكة إلا المرشح **[0]**؛ أما المرحلة الأولى فتجرّب كل المرشحين محليًا.

## المصادر، بالترتيب

1. **سمة أيقونات النظام النشطة** — السمة التي يستخدمها سطح المكتب فعلًا، وكل ما ترثه عبر `Inherits=` (انظر أدناه).
2. **الأيقونات المرفقة** — يربط `data/pacman/images/icons/custom_icons.json` بادئة اسم بدليل فرعي (يُستخدم لحزم لغات LibreOffice).
3. **طبقة الاحتياط** — `hicolor` و`/usr/share/pixmaps`.
4. **مخزن القرص** — الأيقونات النزَّلة سابقًا، `~/.cache/tux-store/icons/<name>.svg`. لا يُراجَع إلا إذا لم تكن السمة تملك شيئًا، كي لا تحجب نسخة قديمة السمة الحالية.
5. **الشبكة** — طلب واحد إلى أيقونة Papirus بحجم 64×64 SVG على `raw.githubusercontent.com` (عبر `curl`).

### البحث عن سمة النظام (`themes.rs`)

يأتي اسم السمة، بالترتيب، من: `$TUX_ICON_THEME`؛ فعلى KDE من `~/.config/kdeglobals` في `[Icons] Theme`؛ وإلا من `gsettings org.gnome.desktop.interface icon-theme` و`gtk-4.0/settings.ini` و`gtk-3.0/settings.ini` (`gtk-icon-theme-name`)، ثم `kdeglobals`. يفوز أول اسم موجود تحت جذر أيقونات. تُتَّبع سلسلة `Inherits=` في `index.theme` الخاصة به؛ ولا تُفحص السمات المثبّتة غير المُختارة. وإن تعذّر الكشف عن أي شيء، تُستخدم كل سمة مثبّتة (السلوك القديم).

لا فهرس لكل ملف ولا مجموعة أدوات GUI مُرتبطة بالوحدة: تُجمع مجلدات `…/apps` للسمات المختارة مرة واحدة (تخطيط hicolor/Papirus `<theme>/<size>/apps` وتخطيط Breeze `<theme>/apps/<size>`)، وتُرتّب بحسب القرب من 64 بكسل (المتغيرة scalable أولًا). البحث هو بضع استدعاءات `stat` لـ `<dir>/<candidate>.svg|png`.

## التحقق

يرفض `is_valid_image(bytes)` صفحات خطأ HTML المقدمة بحالة 200: 8 بايتات على الأقل؛ وتُقبل البادئة السحرية PNG؛ وإلا يجب ألا تبدأ أول 512 بايت بـ `<!doctype`/`<html` ويجب أن تحتوي على `<svg` أو تبدأ بـ `<?xml`.

## سلوك المخزن

- تكتب عمليات الحفظ إلى `<name>.svg.tmp` ثم تُعيد التسمية، كي لا يترك انهيارٌ أيقونة ناقصة.
- الفشل يكتب `<name>.notfound`؛ ويُوثَق به **14 يومًا**، ثم تُعاد المحاولة.
- الإعدادات ← *مسح المخزن* ترسل `ClearIconCache`؛ فتحذف الوحدة **كل شيء** داخل `~/.cache/tux-store` (مع حماية: دليل اسمه حرفيًا `tux-store` فقط)، وتنسى سمة الأيقونات المكتشفة، وتجيب بـ `IconCacheCleared{removed}`. ويتخلص `tux-search` و`tux-install` أيضًا من مخزنيهما في الذاكرة عند هذه الرسالة، وتُعيد الواجهة تحميل الأيقونات الظاهرة.

## الأغلفة

يسرد `scan_covers()` الملفات `data/pacman/images/cover/<app>/*.png|jpg|jpeg`، مُرتَّبة، ويعيد `Cover { name, images }` واحدًا لكل مجلد له صور. لا تفكّ الواجهة ترميز إلا الغلاف المعروض حاليًا.

## تصحيح الأخطاء

يطبع `TUX_LOG=debug` سمة الأيقونات المكتشفة وعدد المجلدات المُفهرسة؛ وتُسجَّل حالات فشل الكتابة إلى المخزن كتحذيرات.

## روابط الأيقونات والأغلفة البعيدة (0.10.0)

الملف `data/pacman/images/remote_images.json` (مرفقة) و`~/.config/tux-store/remote_images.json` (خاص بك؛ ويتقدّم لكل حزمة):

```json
{ "images": { "gcc": { "icon": "https://raw.githubusercontent.com/devicons/devicon/master/icons/gcc/gcc-original.svg" },
              "alacritty": { "icon": "https://…/Alacritty.svg", "covers": ["https://…/shot.png"] } } }
```

قد يكون لكل إدخال أيضًا `"theme": ["icon-name", …]` (يُبحث عنه في سمة أيقوناتك) و`"file": "icon.svg"` (اسم الملف فقط: الصورة تقع **بجانب JSON** الذي ذكرها، وإلا يُبحث عنها في `data/pacman/images/icons/`). تُجرَّب المصادر: سمة ← ملف ← رابط.

ترتيب الأيقونات: إعلان سكربت الإضافة ← أيقونة فئة إضافة مخصّصة (`addon-category-<id>`، من `data/pacman/addon_categories/`) ← أيقونة مرفقة مطابقة ← سمة أيقوناتك (الاسم الدقيق للحزمة عند وجود رابط مُعلَن) ← الملفات المرفقة في `data/pacman/images/icons` ← hicolor/pixmaps ← تنزيل سابق ← **الرابط المُعلَن**. لا تُستخدم إلا روابط `https://` على مضيفات موثوقة؛ وتُقبل PNG وSVG وJPEG. ومصدر `flathub` للفئة هو معرّف التطبيق فقط؛ ويحوّله المتجر إلى `https://dl.flathub.org/media/icons/128x128/<id>.png`. أما الأغلفة: فمجلد `data/pacman/images/cover/<name>/` المحلي يفوز دائمًا؛ وتُخزَّن الأغلفة البعيدة في `~/.cache/tux-store/covers/<name>/`. تُتخطى الروابط الخاطئة أو غير القابلة للوصول وتُسجَّل؛ والرابط الذي يعيد 404 لا تُعاد محاولته مدة 7 أيام.
