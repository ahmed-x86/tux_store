[🇬🇧 English](README.md)

<div dir="rtl">

# Tux Store

**Tux Store** متجر برمجيات لنظام **لينكس**، صُمّم خصيصًا لـ **Arch Linux** والتوزيعات المبنية عليه. هو متجر خفيف وأصلي مكتوب بلغة **Rust** وواجهته بـ **Slint**. يغلّف `pacman` بتجربة تشبه متاجر التطبيقات: تطبيقات مختارة، بحث فوري، تفاصيل حقيقية للاعتماديات والأحجام قبل التثبيت، وشريط تقدّم حيّ يتبع مراحل pacman الفعلية.

وهو **ليس مجرد واجهة لـ pacman**، ولا مجرد مجموعة سكربتات إضافات. كل ما تراه تقريبًا مدفوع بملفات داخل `data/`:

- `data/pacman/categories.json` — أرفف الصفحة الرئيسية المختارة، بالترتيب الذي تختاره.
- `data/pacman/group-families.json` — يدمج المجموعات المتقاربة (GNOME وKDE وXorg…) في عائلة واحدة بدل صفوف كثيرة.
- `data/pacman/hidden_packages.json` — يخفي الحزم من الرئيسية والبحث والتصنيفات والمجموعات والمستودعات، واختياريًا من تبويب المثبّتة.
- `data/pacman/special_case_packages/` — إضافات وحزم لغات مرتبطة بحزمة أم (LibreOffice وVLC وWine وVim…).
- `data/pacman/addon_categories/` — فئات إضافية مخصّصة بعناوين وأيقونات وكلمات بحث خاصة، بجانب فئات AppStream.
- `data/scripts/` — باقات إضافات تفاعلية: ملف JSON واحد يصف تدفّق تثبيت وإزالة موجّهًا، مع متغيرات وفحوص واختيارات وتقدّم ولقطات شاشة وبصمات تثبيت. وكل سكربت يعلن مدير الحزم الذي يعمل معه عبر `"package_manager"`، وتأتي السكربتات الرسمية بملفاتها المساعدة وأيقوناتها هنا.
- `data/pacman/images/` — أيقونات مضمّنة، وأسماء بديلة لكل حزمة، وروابط أيقونات عن بُعد، وشريط أغلفة الصفحة الرئيسية.
- `data/pacman/screenshots/` — لقطات شاشة لكل حزمة أو إضافة، من ملفات محلية أو روابط موثوقة أو Flathub.

كل ملف بيانات يُعلن مدى انطباقه عبر `package_manager` (`pacman` / `apt` /
`dnf` / `any`) أو يعيش في مجلد الخلفية الخاص به تحت `data/` (`data/pacman/` أو
`data/apt/` أو `data/dnf/`: `categories.json`, `hidden_packages.json` …)؛
وبيانات اللقطات تربط اسمًا لكل خلفية في
`"packages": {"pacman": …, "apt": …, "dnf": …}`.

دعم Arch (`pacman` / `libalpm`) وعائلة Debian (`apt` / `dpkg`) وعائلة
Red Hat (`dnf` / `rpm`) مدعوم اليوم، مع العلم أن **دعم `dnf` ما زال أوليًا (beta) — ناقصًا
وغير مستقر بعد** (تفاصيل ما يعمل وما لا يعمل في [DOCS_AR/DNF_SYSTEM.md](DOCS_AR/DNF_SYSTEM.md)).
ولا تزال سكربتات الإضافات تُصفَّى حسب `package_manager`.

![platform](https://img.shields.io/badge/platform-Arch%20Linux-1793d1)
![language](https://img.shields.io/badge/language-Rust-dea584)
![ui](https://img.shields.io/badge/UI-Slint-orange)
![release](https://img.shields.io/badge/package-pkg.tar.zst-1793d1)

## لقطات الشاشة

</div>

<table>
  <tr>
    <td align="center">
      <div>
        <img src="image1.png" alt="الصفحة الرئيسية" width="100%">
        <div><strong>الصفحة الرئيسية</strong></div>
      </div>
    </td>
    <td align="center">
      <div>
        <img src="image2.png" alt="تفاصيل الحزمة" width="100%">
        <div><strong>تفاصيل الحزمة</strong></div>
      </div>
    </td>
  </tr>
  <tr>
    <td align="center">
      <div>
        <img src="image3.png" alt="حزمة مع إضافات اللغات" width="100%">
        <div><strong>حزمة مع إضافات اللغات</strong></div>
      </div>
    </td>
    <td align="center">
      <div>
        <img src="image4.png" alt="البحث عن حزمة" width="100%">
        <div><strong>البحث عن حزمة</strong></div>
      </div>
    </td>
  </tr>
  <tr>
    <td align="center">
      <div>
        <img src="image5.png" alt="الإعدادات" width="100%">
        <div><strong>الإعدادات</strong></div>
      </div>
    </td>
    <td align="center">
      <div>
        <img src="image6.png" alt="التصنيفات" width="100%">
        <div><strong>التصنيفات</strong></div>
      </div>
    </td>
  </tr>
</table>

<div dir="rtl">

## كيف يُبنى

ناتج البناء ملف تنفيذي صغير حوله مكتبات مشتركة (`.so`). لا تنادي المكتبات بعضها مباشرة، بل تتخاطب عبر ناقل رسائل واحد:

</div>

```
target/release/
├── tux-store              الملف التنفيذي (بلا منطق تطبيق)
├── libtux_ui.so           الواجهة (Slint)
├── libtux_search.so       الكتالوج والبحث والتفاصيل وقوائم المثبّت والتحديثات
├── libtux_thumbnail.so    الأيقونات وصور الأغلفة
├── libtux_apt.so          وحدة apt اختيارية (استعلامات apt تعمل داخل libtux_search.so عبر tux-apt)
├── libtux_dnf.so          وحدة dnf اختيارية (استعلامات dnf تعمل داخل libtux_search.so عبر tux-dnf)
└── libtux_install.so      عمليات pacman / apt / dnf بصلاحيات root
```

<div dir="rtl">

لا تتفرّع `tux-search` و`tux-install` على الخلفية أبدًا: فهما يستدعيان سمة `PackageEngine` من `tux-prime-package-manager` فقط، وتبني `tux-backend` المحرك المناسب مرة واحدة عند بدء التشغيل (راجع [ENGINE_TRAIT.md](DOCS_AR/ENGINE_TRAIT.md)).

التفاصيل تبدأ من [صفحة الوثائق الرئيسية](DOCS/README.md) (بالعربية: [DOCS_AR/README.md](DOCS_AR/README.md)).

## المميزات

- **صفحة رئيسية منسّقة** — أقسام تُقرأ من `data/pacman/categories.json` مع شريط أغلفة في الأعلى.
- **تصنيفات ومجموعات ومستودعات** — تُكتشف من AppStream و`pacman` على جهازك، مع دمج المجموعات المتقاربة.
- **إخفاء الحزم** — اكتب أسماء الحزم في `hidden_packages.json` لتختفي من البحث والرئيسية والتصنيفات والمجموعات والمستودعات.
- **بحث فوري** أثناء الكتابة، مع ترتيب النتائج وتقسيمها إلى صفحات.
- **تفاصيل حقيقية للأحجام** — الاعتماديات والأحجام تأتي من محلّل pacman نفسه (`pacman -Sp`).
- **شريط تقدّم موزون** يتبع مراحل التنزيل ثم التحقق ثم التثبيت، ولا يعرض 100% قبل أن ينتهي pacman فعلاً.
- **تبويب المثبّتة** — الحزم التي ثبّتّها صراحةً، مع فلتر.
- **تبويب التحديثات** — قائمة الترقيات المعلّقة (عبر `checkupdates` إن وُجد) وزر **Update all**.
- **خمسة أنماط للحذف** — من الحذف البسيط إلى التنظيف الكامل.
- **إضافات وحزم لغات** من ملفات `data/pacman/special_case_packages/*.json`، وإضافات تفاعلية تظهر في التصنيفات عبر `"category"` وتُحدَّد مدير الحزم الذي تعمل معه عبر `"package_manager"` (`pacman` / `apt` / `dnf` / `any`)؛ وتقدّم وحدة apt عروض الحزم على عائلة Debian، ووحدة dnf (beta) عروض الحزم على عائلة Fedora/RHEL.
- **أيقونات ذكية** — الكاش ثم الأيقونات المضمّنة ثم ثيم النظام ثم طلب واحد من Papirus، مع كاش للفشل.
- **زر رجوع** يعيدك عبر الحزم التي فتحتها من الاقتراحات والإضافات.
- **ثيم داكن/فاتح** يُحفظ بين التشغيلات.

## المتطلبات

- Arch Linux مع `pacman` و`polkit` (لـ `pkexec`) و`util-linux` (لأمر `script`).
- اختياري: `pacman-contrib` لفحص التحديثات بأمان.
- للبناء: `rust` و`base-devel` و`fontconfig` و`libxkbcommon` و`libglvnd`.

## التثبيت

**من إصدار جاهز** (صفحة Releases):

</div>

```bash
sudo pacman -U tux-store-<version>-1-x86_64.pkg.tar.zst
# أو .deb (Debian / Ubuntu):
sudo apt install ./tux-store_<version>_amd64.deb
# أو .rpm (Fedora / عائلة RHEL):
sudo dnf install ./tux-store-<version>-1.x86_64.rpm
# أو النسخة المحمولة، تعمل من مكانها:
tar xzf tux-store-<version>-x86_64-linux.tar.gz
./tux-store-<version>/tux-store
```

<div dir="rtl">

**من المصدر:**

</div>

```bash
cargo build --release          # يبني الملف التنفيذي وكل مكتبات libtux_*.so
./target/release/tux-store
```

<div dir="rtl">

للتثبيت في النظام: `sudo make install` أو `cd packaging && makepkg -si`.

> ملاحظة: الأمر `cargo run` وحده لا يكفي، لأنه يبني الملف التنفيذي فقط دون المكتبات. استخدم `cargo build --release` أولاً.

## الاستخدام

</div>

```bash
tux-store                          # تشغيل المتجر
tux-store openpackage firefox      # فتح صفحة حزمة مباشرة
TUX_LOG=debug tux-store            # سجل مفصّل (error|warn|info|debug|trace)
```

<div dir="rtl">

| المتغيّر | الوظيفة |
|---|---|
| `TUX_LOG` | مستوى السجل |
| `TUX_MODULE_DIR` | مكان البحث عن `libtux_*.so` |
| `TUX_DATA_DIR` | مكان `categories.json` والأيقونات والأغلفة |
| `TUX_LAZY_STATS` | عند ضبطه بـ`1` يطبع إحصاءات التحميل الكسول عند الإغلاق (اختياري) |
| `TUX_BACKEND` | فرض مدير الحزم (`pacman` أو `apt` أو `dnf` …) |

الإعدادات والكاش: `~/.config/tux-store/` و`~/.cache/tux-store/`.

## التحميل الكسول

لا يحمّل المتجر إلا ما يظهر أمامك: أيقونات البطاقات الظاهرة فقط، وقسمًا واحدًا من القائمة الجانبية عند فتحه، ولقطات صفحة الحزمة التي تفتحها، وصور الغلاف المعروض فقط. القوائم الكبيرة تبقى مقسّمة إلى صفحات. التفاصيل في [صفحة الوثائق الرئيسية](DOCS/README.md) (بالعربية: [DOCS_AR/README.md](DOCS_AR/README.md)).

## التوثيق

ابدأ من [الصفحة الرئيسية للوثائق](DOCS/README.md): البنية، وسمة محرك الحزم، وناقل الرسائل، وطبقة pacman، والمثبّت، والأيقونات، والواجهة، والتحميل الكسول، والإضافات، والإصدارات، والمساهمة — وكل صفحة مُرتبطة من هناك. والترجمة العربية الكاملة من [الصفحة الرئيسية العربية](DOCS_AR/README.md).

## المساهمة

اقرأ قسم المساهدة والإصدارات من [الصفحة الرئيسية للوثائق](DOCS/README.md) (بالعربية: [DOCS_AR/README.md](DOCS_AR/README.md)). الإصدارات يبنيها الملف `.github/workflows/release.yml`.

## الرخصة

GPL-3.0-or-later — انظر [LICENSE](LICENSE).

</div>