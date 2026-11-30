> ترجمة عربية لملف [DOCS/RELEASING.md](../DOCS/RELEASING.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# إصدار النسخة

الملف: `.github/workflows/release.yml`

يعمل سير العمل داخل حاوية **`archlinux:latest`**، ويبني مرة واحدة، وينتج:

| الأداة | المحتويات |
|---|---|
| `tux-store-<version>-x86_64-linux.tar.gz` | بناء محمول: `tux-store`, `libtux_*.so`, `data/`, `LICENSE`, `README.md`؛ يعمل في مكانه |
| `tux-store-<version>-1-x86_64.pkg.tar.zst` | حزمة Arch يبنيها `makepkg` من `packaging/PKGBUILD` |
| `SHA256SUMS` | مجموع التحقق من الملفين |

## المُحفّزات

- **دفع وسم (tag)** `v*` (مثل `v0.2.1`): يبني ثم ينشر إصدار GitHub بالملفات الثلاثة.
- **تشغيل يدوي** (*Actions → Release → Run workflow*): يبني ويرفع الملفات كأدوات لسير العمل فقط.

الإصدار هو الوسم دون حرف `v` الأول؛ وفي التشغيل اليدوي هو `version` في `Cargo.toml` الجذري.

## الخطوات

1. ثبّت تبعيات البناء بـ `pacman` (`base-devel`, `rust`, `git`, ومكتبات Slint النظامية).
2. أنشئ مستخدمًا `builder` غير متميّز — إذ يرفض `makepkg` العمل كجذر.
3. يشغّل `makepkg` الملف `packaging/PKGBUILD`، الذي يترجم مساحة العمل كلها (`cargo build --release`) وينفّذ `make install` داخل الحزمة.
4. يُجمَّع ملف الأرشيف من مجلد `target/release` الجاهز (دون ترجمة ثانية).
5. تُكتب مجموع التحقق ويُرفع كل شيء.

## إصدار نسخة جديدة

```bash
# bump `version` in Cargo.toml (workspace) and, optionally, pkgver in packaging/PKGBUILD
git commit -am "Release 0.2.1"
git tag v0.2.1
git push origin main v0.2.1
```

## تثبيت النتيجة

```bash
sudo pacman -U tux-store-0.2.1-1-x86_64.pkg.tar.zst
# or
tar xzf tux-store-0.2.1-x86_64-linux.tar.gz && ./tux-store-0.2.1/tux-store
```

## ملاحظات

- حزم Arch هي `.pkg.tar.zst` افتراضيًا. وللحصول على `.pkg.tar.gz` بدلًا منها، صدّر `PKGEXT=.pkg.tar.gz` لخطوة `makepkg`؛ و`pacman -U` يثبّت أيًّا منهما.
- تبعيات التشغيل للحزمة: `pacman polkit util-linux xdg-utils fontconfig libxkbcommon libglvnd`؛ و`pacman-contrib` اختيارية لتبويب Updates.
- يتجاوز سير العمل قيمة `pkgver` من الوسم، لذا لا يحتاج `packaging/PKGBUILD` إلى تعديل مع كل إصدار.
