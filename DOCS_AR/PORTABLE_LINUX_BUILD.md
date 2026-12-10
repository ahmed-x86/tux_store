> ترجمة عربية لملف [DOCS/PORTABLE_LINUX_BUILD.md](../DOCS/PORTABLE_LINUX_BUILD.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# البناء المحمول لـ Linux (tar.gz + .deb)

> الإنجليزية: [DOCS/PORTABLE_LINUX_BUILD.md](../DOCS/PORTABLE_LINUX_BUILD.md).

يبني عمل `ubuntu` في [`.github/workflows/release.yml`](../.github/workflows/release.yml)
والسكربت `packaging/build-portable.sh` النسختين المحمولتين. حزمة Arch
`.pkg.tar.zst` **لا تتأثر**: ما زالت تُبنى بـ `makepkg` داخل
`archlinux:latest` بالخصائص الافتراضية لـ Cargo.

## لماذا ظهرت المشكلتان

1. كان `libalpm.so.16` تبعية **وقت الربط**. حزمة `alpm` تستخدم
   `pkg-config`، ولأن `tux-store` و `tux-install` و `tux-search` تربط رليب
   `tux-libalpm`، كان لدى الملف التنفيذي وهذه الوحدات `NEEDED` لـ
   `libalpm.so.16`، فلا تفتح بدونها إطلاقًا.
2. جاء `GLIBC_2.43` من رمزين رياضيين في `libtux_ui.so`
   (`objdump -T libtux_ui.so | grep GLIBC_2.43` → `atan2f`، `acosf`). كان
   الأرشيف القديم يُجمَّع من بناء Arch (glibc 2.44)، فكان يحتاج glibc أحدث من
   2.39 الموجود في Ubuntu 24.04.

## الخيار: ميزة Cargo لا dlopen

`libalpm` تبعية وقت ترجمة لأربعة ملفات مصدر
(`libalpm/{config,mod,query,transaction}.rs`) وفيها عشرات استدعاءات `alpm_*`.
تنفيذها بـ `dlopen` يعني إعادة كتابة كل هذه الواجهة كمؤشرات دوال. بدلًا من ذلك:

- `crates/tux-libalpm/Cargo.toml`: `default = ["libalpm"]`،
  `libalpm = ["dep:alpm"]`؛ و `alpm` اختيارية.
- ملف `Cargo.toml` الجذري يعرّف `tux-libalpm` بـ `default-features = false`
  حتى لا تُفعّل الميزة خلسةً عبر تبعية أخرى.
- Arch: `cargo build --profile dist` عادي → الميزة مفعّلة → نفس محرك libalpm
  كما كان تمامًا.
- Ubuntu: `cargo build --profile dist --workspace --no-default-features` →
  الميزة مطفأة → وحدة `libalpm` لا تُترجَم، ويبقى Direct فقط.
- اختيار libalpm في بناء بلا الميزة يُتجاهل مع رسالة `Notice` تُكتب في السجل،
  والخيار مخفي في الإعدادات، والإعداد المحفوظ يُعاد إلى Direct عند البدء. لا
  تعطل ولا مكتبة مفقودة.

محرك Direct لا يحتاج libalpm أيضًا للكشف عن الرجع للإصدار:
`tux_pacman::vercmp::vercmp` نقل صرف بلغة Rust لخوارزمية pacman
`alpm_pkg_vercmp` (epochs، pkgrel، مقاطع رقمية/حرفية، أصفار بادئة، `~`).
الاختبارات تغطي هذه الحالات، وقورنت أثناء التطوير بأداة `vercmp` الحقيقية على
722 زوجًا.

## لماذا ubuntu:22.04

glibc 2.35 هو أدنى أساس بين توزيعات LTS المستخدمة حاليًا (22.04 نفسها،
Debian 12 بـ 2.36، و24.04 بـ 2.39). البناء هناك يعني أن الملفات لا تطلب إلا
رموز `GLIBC_2.34`/`GLIBC_2.35` وتعمل على الأنظمة الأقدم والأحدث. يُثبَّت Rust
داخل الحاوية عبر `rustup`، فالسلسلة الحديثة مع مكتبة C قديمة.

## ماذا ينتج البناء

| الملف | المحتويات |
|---|---|
| `tux-store-<version>-x86_64-linux.tar.gz` | `tux-store`، `libtux_*.so`، `data/`، `LICENSE`، `README.md` — يعمل في مكانه |
| `tux-store_<version>_amd64.deb` | `/usr/bin`، `/usr/lib/tux-store`، `/usr/share/tux-store`، ملف desktop، `DEBIAN/control` |

يفشل `packaging/check-portable.sh` العمل إذا كان أي ملف:

- يحوي `NEEDED` لـ `libalpm`،
- يطلب رمز glibc أحدث من 2.35،
- فيه مكتبة مشتركة غير محلولة.

## السلوك بدون مُكيّف حزم

`TUX_BACKEND=pacman ./tux-store` على Ubuntu لا يتعطل ولا يعلّق. يُتحقق من
وجود الأمر/قاعدة البيانات؛ وإذا المدير غير موجود يُكتب سطر سجل صغير غير حاجب
("pacman is not available on this machine; detecting automatically") ثم يعمل
الكشف التلقائي. على Ubuntu يعني ذلك `apt` → `Capabilities::APT` عبر
`tux-prime-package-manager` إلى `tux-apt`؛ وعلى Fedora يعني `dnf` →
`Capabilities::DNF` إلى `tux-dnf`. أمّا المديرون بلا مُكيّف (`zypper`، `nix`)
فيرجعون إلى `ADDONS_ONLY` ويعرضون فقط سكربتات الإضافات المطابقة. راجع
[APT_SYSTEM.md](APT_SYSTEM.md) و[DNF_SYSTEM.md](DNF_SYSTEM.md).
