> ترجمة عربية لملف [DOCS/RELEASING.md](../DOCS/RELEASING.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# إصدار النسخة

الملف: `.github/workflows/release.yml`

يُبنى الإصدار في **حاويتين مستقلتين** ثم ينشره عمل ثالث:

| العمل | الحاوية | الأداة |
|---|---|---|
| `arch` | `archlinux:latest` | `tux-store-<version>-1-x86_64.pkg.tar.zst` فقط — سلوك `makepkg` و `packaging/PKGBUILD` كما هو |
| `ubuntu` | `ubuntu:22.04` | `tux-store-<version>-x86_64-linux.tar.gz` (نفس الاسم والنمط) و `tux-store_<version>_amd64.deb` |
| `release` | `ubuntu-latest` | ينزّل الاثنين، يكتب `SHA256SUMS`، وينشر إصدار GitHub |

يحتوي الأرشيفان على كل ملفات `libtux_*.so`، بما فيها `libtux_apt.so` الاختيارية
(وحدة الناقل الخاصة بـ apt من `crates/tux-apt-module`)؛ ويمكن لتثبيت pacman فقط
حذف هذا الملف.

كل من الأرشيف المحمول و`.deb` يأتيان من بناء **Ubuntu 22.04** (أساس glibc
2.35). يستخدم هذا البناء:
`cargo build --profile dist --workspace --no-default-features`.

- ميزة `libalpm` Cargo **مطفأة**، فلا `tux-store` ولا أي `libtux_*.so` فيه `NEEDED` لـ `libalpm.so`.
- محرك Direct فقط هو المُترجَم؛ خيار libalpm مخفي، وإذا كان محفوظًا في الإعدادات يرجع إلى Direct مع إشعار صغير.
- لا توجد رموز أحدث من `GLIBC_2.35` (المشكلة القديمة `GLIBC_2.43` في `atan2f` / `acosf` جاءت من بناء `libtux_ui.so` على Arch).
- مع وجود apt يستخدم المتجر الآن مُكيّف apt (مكتبة `tux-apt` rlib إضافة إلى `libtux_apt.so` الاختيارية) لعروض الحزم؛ ولا تزال إضافات السكربتات تُصفَّى حسب `package_manager` (`apt` أو `any`). أمّا المديرون بلا مُكيّف (dnf و zypper و nix) فيفتحون بوضع الإضافات فقط.

راجع [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md) للسبب وسكربت التحقق `packaging/check-portable.sh`.

## المُحفّزات

- **دفع وسم (tag)** `v*` (مثل `v0.2.1`): يبني الحاويتين ثم ينشر إصدار GitHub بكل الملفات و `SHA256SUMS`.
- **تشغيل يدوي** (*Actions → Release → Run workflow*): يبني ويرفع الملفات كأدوات لسير العمل فقط.

الإصدار هو الوسم دون حرف `v` الأول؛ وفي التشغيل اليدوي هو `version` في `Cargo.toml` الجذري.

## الخطوات

1. **arch** يثبّت تبعيات البناء بـ `pacman`، وينشئ مستخدم `builder` غير متميّز، ويشغّل `makepkg` من `packaging/`، ثم يتحقق أن كل `libtux_*.so` يُحمَّل بـ dlopen. يبني Cargo بالخصائص الافتراضية، فحزمة Arch ما زالت تدعم pacman و libalpm.
2. **ubuntu** يثبّت التبعيات بـ `apt`، وينصّب Rust المستقر عبر `rustup`، ثم يشغّل `packaging/build-portable.sh`. السكربت يترجم بـ `--no-default-features`، ويجمّع الأرشيف و `.deb` (بما فيه `DEBIAN/control`)، ويشغّل `packaging/check-portable.sh`.
3. **release** يدمج الأداتين، يكتب `SHA256SUMS`، وينشر الإصدار.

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
# أو محمولًا:
tar xzf tux-store-0.2.1-x86_64-linux.tar.gz && ./tux-store-0.2.1/tux-store
```

## ملاحظات

- حزم Arch هي `.pkg.tar.zst` افتراضيًا (`PKGEXT` يمكنه تغييرها).
- تبعيات Arch وقت التشغيل: `pacman polkit util-linux xdg-utils fontconfig libxkbcommon libglvnd`؛ و `pacman-contrib` اختيارية لتبويب Updates.
- تبعيات النسخة المحمولة: `libc6 (>= 2.35)`, `libgcc-s1`, `libfontconfig1`, `curl`, `xdg-utils`, `polkit`, `util-linux`.
- `TUX_BACKEND=pacman` على جهاز غير Arch لم يعد يتعطل ولا يعلّق: يُتحقق من وجود الأمر/قاعدة البيانات، يُعرض إشعار، ثم يعمل الكشف التلقائي.
