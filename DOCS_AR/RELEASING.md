> ترجمة عربية لملف [DOCS/RELEASING.md](../DOCS/RELEASING.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# إصدار النسخة

الملف: `.github/workflows/release.yml`

يُبنى الإصدار في **ثلاث حاويات مستقلة** ثم ينشره عمل رابع:

| العمل | الحاوية | الأداة |
|---|---|---|
| `arch` | `archlinux:latest` | `tux-store-<version>-1-x86_64.pkg.tar.zst` فقط — سلوك `makepkg` و `packaging/PKGBUILD` كما هو |
| `ubuntu` | `ubuntu:22.04` | `tux-store-<version>-x86_64-linux.tar.gz` (نفس الاسم والنمط) و `tux-store_<version>_amd64.deb` |
| `fedora` | `fedora:latest` | `tux-store-<version>-1.x86_64.rpm` — بـ `rpmbuild` من `packaging/tux-store.spec` عبر `packaging/build-rpm.sh` |
| `release` | `ubuntu-latest` | ينزّل الثلاثة، يكتب `SHA256SUMS`، وينشر إصدار GitHub |

تحتوي الأدوات الثلاث على كل ملفات `libtux_*.so` (`libtux_ui.so` و`libtux_search.so`
و`libtux_install.so` و`libtux_thumbnail.so` و`libtux_script.so`؛ و`tux-libalpm` مكتبة rlib فقط).
وتُبنى خلفيتا `tux-apt` و`tux-dnf` مباشرةً داخل `tux-prime-package-manager`
كمكتبات rlib دون ملفات `libtux_apt.so` أو `libtux_dnf.so` منفصلة.

يُبنى الـ `.rpm` في حاوية `fedora` بنفس أسلوب بناء `arch` (بناء أصلي داخل
التوزيعة بكل السلسلة المتاحة)، لكن بعلامتي البناء `--profile dist` و
`--no-default-features` نفسيَين المَعتمدَين في البناء المحمول: لا محرك libalpm، ولا شيء يربط `libdnf` أو `librpm`
(فمُكيّف dnf يشغّل `dnf`/`rpm` كأوامر فرعية)، فيعمل الـ RPM على توزيعات
RHEL (Fedora، RHEL، CentOS Stream، Rocky، AlmaLinux) حيث `dnf` و`rpm` موجودان
أصلاً. ترتيبه يطابق متتبّع الوحدات: `/usr/bin/tux-store` يجد الوحدات في
`/usr/lib/tux-store` (استعلام `<exe>/../lib/tux-store`) وشجر البيانات في
`/usr/share/tux-store`.

كل من الأرشيف المحمول و`.deb` يأتيان من بناء **Ubuntu 22.04** (أساس glibc
2.35). يستخدم هذا البناء:
`cargo build --profile dist --workspace --no-default-features`.

- ميزة `libalpm` Cargo **مطفأة**، فلا `tux-store` ولا أي `libtux_*.so` فيه `NEEDED` لـ `libalpm.so`.
- محرك Direct فقط هو المُترجَم؛ خيار libalpm مخفي، وإذا كان محفوظًا في الإعدادات يرجع إلى Direct مع إشعار صغير في السجل.
- لا توجد رموز أحدث من `GLIBC_2.35` (المشكلة القديمة `GLIBC_2.43` في `atan2f` / `acosf` جاءت من بناء `libtux_ui.so` على Arch).
- مع وجود apt يستخدم المتجر خلفية `tux-apt` عبر `tux-prime-package-manager`؛
  ومع وجود dnf يستخدم خلفية `tux-dnf`. وتُصفّى إضافات السكربتات حسب
  `package_manager` (`apt` أو `dnf` أو `any`). أمّا المديرون بلا مُكيّف
  (zypper و nix) فيفتحون بوضع الإضافات فقط.

راجع [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md) للسبب وسكربت التحقق `packaging/check-portable.sh`.

## المُحفّزات

- **دفع وسم (tag)** `v*` (مثل `v0.2.1`): يبني الحاويتين ثم ينشر إصدار GitHub بكل الملفات و `SHA256SUMS`.
- **تشغيل يدوي** (*Actions → Release → Run workflow*): يبني ويرفع الملفات كأدوات لسير العمل فقط.

الإصدار هو الوسم دون حرف `v` الأول؛ وفي التشغيل اليدوي هو `version` في `Cargo.toml` الجذري.

## الخطوات

1. **arch** يثبّت تبعيات البناء بـ `pacman`، وينشئ مستخدم `builder` غير متميّز، ويشغّل `makepkg` من `packaging/`، ثم يتحقق أن كل `libtux_*.so` يُحمَّل بـ dlopen. يبني Cargo بالخصائص الافتراضية، فحزمة Arch ما زالت تدعم pacman و libalpm.
2. **ubuntu** يثبّت التبعيات بـ `apt`، وينصّب Rust المستقر عبر `rustup`، ثم يشغّل `packaging/build-portable.sh`. السكربت يترجم بـ `--no-default-features`، ويجمّع الأرشيف و `.deb` (بما فيه `DEBIAN/control`)، ويشغّل `packaging/check-portable.sh`.
3. **fedora** يثبّت سلسلة البناء (`cargo`، `rust`، حزم تطوير xcb/x11/wayland التي يرتبط بها Slint، إضافة إلى `dnf` و`rpm-build`) ويشغّل `packaging/build-rpm.sh`: يترجم مساحة العمل بـ `--profile dist --no-default-features`، ويحزم شجرة المصدر في أرشيف مصادر rpmbuild مع استبدال الإصدار في `packaging/tux-store.spec`، ويشغّل `rpmbuild -bb` ثم يجمع `tux-store-<version>-1.x86_64.rpm` في `dist/`.
4. **release** يدمج الأدوات الثلاث، يكتب `SHA256SUMS`، وينشر الإصدار.

## إصدار نسخة جديدة

```bash
# bump `version` in Cargo.toml (workspace); pkgver in PKGBUILD is set from the tag
git commit -am "Release 0.2.1"
git tag v0.2.1
git push origin main v0.2.1
```

## تثبيت النتيجة

```bash
# Arch (دعم pacman/libalpm كامل)
sudo pacman -U tux-store-0.2.1-1-x86_64.pkg.tar.zst

# Debian / Ubuntu / أي glibc >= 2.35 (دعم apt، بلا libalpm)
sudo apt install ./tux-store_0.2.1_amd64.deb

# Fedora / RHEL / CentOS Stream / Rocky / AlmaLinux (مُكيّف dnf مدمج، بلا libalpm)
sudo dnf install ./tux-store-0.2.1-1.x86_64.rpm

# أو محمولًا:
tar xzf tux-store-0.2.1-x86_64-linux.tar.gz && ./tux-store-0.2.1/tux-store
```

## ملاحظات

- حزم Arch هي `.pkg.tar.zst` افتراضيًا (`PKGEXT` يمكنه تغييرها).
- تبعيات Arch وقت التشغيل: `pacman polkit util-linux xdg-utils fontconfig libxkbcommon libglvnd`؛ و `pacman-contrib` اختيارية لتبويب Updates.
- تبعيات النسخة المحمولة: `libc6 (>= 2.35)`, `libgcc-s1`, `libfontconfig1`, `curl`, `xdg-utils`, `polkit`, `util-linux`.
- `TUX_BACKEND=pacman` على جهاز غير Arch لم يعد يتعطل ولا يعلّق: يُتحقق من وجود الأمر/قاعدة البيانات، يُسجّل إشعار، ثم يعمل الكشف التلقائي.
