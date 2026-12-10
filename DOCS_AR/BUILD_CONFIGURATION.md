# إعداد البناء (`build.sh` وميزات Cargo والتحقق)

اختيار مديري الحزم الموجودين داخل أي بناء يتم **وقت الترجمة**. الـ backends
(`tux-pacman` و`tux-libalpm` و`tux-apt` و`tux-dnf`) مكتبات rlib تربطها
`tux-prime-package-manager` داخل المضيف وداخل **كل** ملف `libtux_*.so`؛ لا توجد
ملفات `.so` منفصلة لكل backend. أي backend غير مختار لا يُترجَم ولا يُربَط في أي
مكان. بعدها يختار الاكتشاف وقت التشغيل (`detect()`) من بين ما تمت ترجمته فقط.

## ميزات Cargo (في `tux-prime-package-manager`)

| الميزة | ما تُترجمه | ملاحظات |
|---|---|---|
| `pacman` | `tux-pacman` + `tux-libalpm` (محرك Direct فقط) | |
| `libalpm` | محرك libalpm داخل العملية | تفعّل `pacman`؛ تحتاج `libalpm >= 16` وقت البناء |
| `apt` | `tux-apt` | |
| `dnf` | `tux-dnf` | |
| `addons-only` | لا شيء | سكربتات الإضافات فقط؛ الطريقة الوحيدة للبناء بلا backend |
| `packagekit` | `tux-packagekit` | هيكل أولي (scaffold) وغير قابل للاختيار بعد؛ يحتاج `apt` أو `dnf` |
| `second-flatpak` و`second-snap` | `tux-second-package-manager` | هياكل أولية لمديري الحزم الثانويين |

الحزم المجمّعة: `portable` = `pacman` + `apt` + `dnf` (بدون مكتبات C، وهي ما تشحنه
بناءات Fedora وUbuntu)، و`all` = `portable` + `libalpm` (بناء Arch، وهي الـ `default`).

بدون أي ميزة backend يفشل البناء برسالة `compile_error!`، لذلك
`cargo build --no-default-features` وحده خطأ. مثال بـ cargo مباشرة:

```sh
cargo build --profile dist --workspace --no-default-features \
  --features tux-prime-package-manager/apt,tux-prime-package-manager/dnf \
  --exclude tux-pacman --exclude tux-libalpm
```

crates الـ backend أعضاء في الـ workspace، فـ `--workspace` كان سيترجم غير
المختار منها (دون ربطه). `build.sh` يضيف `--exclude` تلقائيًا.

## `build.sh`

```
./build.sh                         تفاعلي على الطرفية، وإلا الافتراضي
./build.sh --yes                   الافتراضي بلا أسئلة
./build.sh --with-backends=apt,dnf --dist
./build.sh --enable-apt --disable-libalpm
./build.sh --with-backends=pacman,libalpm
./build.sh --with-second-managers=flatpak,snap
./build.sh --list-backends
./build.sh --dry-run ...           تحقق واطبع الخطة دون بناء
```

صياغة الأعلام تتبع اصطلاح autoconf/ffmpeg: `--with-X=LIST` لمجموعة صريحة،
و`--enable-X` / `--disable-X` لتعديل المجموعة الافتراضية، ولا يمكن خلط الشكلين.
المجموعة الافتراضية: `all` إن نجح `pkg-config libalpm >= 16` وإلا `portable`؛
والمتغير `TUX_PORTABLE=1` يفرض `portable`.

التحقق (يخرج بالرمز 2 دون بناء): أسماء غير معروفة؛ مجموعة backends فارغة (إلا مع
`--allow-addons-only`)؛ `libalpm` بدون ملفات التطوير (تحذير فقط مع `--dry-run`)؛
`packagekit` بدون `apt` أو `dnf`؛ عدم اختيار أي واجهة. اختيار `libalpm` بدون
`pacman` يضيف `pacman` ويخبرك بذلك. قبل البناء يطبع السكربت الـ backends
والمديرين الثانويين والواجهات والـ profile وعدد المهام وأمر cargo الفعلي. خيارات أخرى:
`--dev` / `--dist` و`--jobs=N` و`--cargo-args="..."` و`--no-verify`.

### الواجهات (Frontends)

**الواجهة الرسومية فقط** موجودة. المضيف يشغّل الوحدة التي تُرجع
`tux_module_main_loop() == 1` ولا يوفّرها إلا `tux-ui`. وسائط سطر أوامر المضيف
(`--dump-taxonomy` و`--check-script` و`openpackage`) أوامر صيانة وليست CLI. لذلك
يقبل `build.sh` الخيارين `--cli` و`--tui` ويرفضهما مع شرح. الـ CLI سيكون crate
وحدة جديدة تتحدث عبر ناقل الرسائل الحالي، والـ TUI يحتاج فوق ذلك مكتبة واجهة طرفية
جديدة؛ كلاهما ميزتان منفصلتان وليستا مجرد علم بناء.

## إثبات غياب الـ backend

الـ backends المكتوبة بـ Rust فقط لا تضيف مدخل `NEEDED` والبناءات النهائية
مجرّدة من الرموز، فلا يكشف `readelf` أو `nm` وجود كود apt أو dnf داخل الملف. لذلك
تضع كل crate نصًا فريدًا `tux-backend-marker:<key>` داخل كل ملف ثنائي يربطها.
السكربت `packaging/verify-build.sh --expect=LIST [BIN_DIR]` يبحث عنه في المضيف وكل
`libtux_*.so`:

- الـ backend المتوقع يجب أن يظهر في ملف واحد على الأقل (الوحدات التي تكتشف المدير
  فقط لا تحوي كل المحركات)؛
- الـ backend غير المتوقع يجب ألا يظهر في أي ملف؛
- و`libalpm` يجب ألا يكون مدخل `NEEDED` ما لم يكن متوقعًا.

`build.sh` يشغّله بعد البناء، و`packaging/check-portable.sh` يشغّله للبناء المحمول
(والمتغير `EXPECT_BACKENDS` يغيّر القيمة الافتراضية `pacman,apt,dnf`). المضيف يسجّل
عند البدء الـ backends المترجمة والمحركات البديلة والمديرين الثانويين
(`[host] compiled backends: ...`).

## لم يُتحقق منه في بيئة الكتابة

بناء مع libalpm (لا توجد ملفات تطويره هناك)، وتشغيل الواجهة، وأساس glibc في Ubuntu
22.04. شغّل `./build.sh --dist` على Arch و`packaging/check-portable.sh` في حاوية
Ubuntu مرة واحدة.
