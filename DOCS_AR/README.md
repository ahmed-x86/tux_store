> ترجمة عربية لملف [DOCS/README.md](../DOCS/README.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

> الفهرس الإنجليزي: [DOCS/README.md](../DOCS/README.md). عند أي تعارض، تُعد النسخة الإنجليزية هي المرجع.

# وثائق Tux Store

ابدأ بـ [ARCHITECTURE.md](ARCHITECTURE.md)، ثم اقرأ الصفحات التي تناسب ما تغيّره.

## الأساس

| الوثيقة | ما تغطّيه |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | البرنامج المضيف، وحدات `.so`، ناقل الرسائل، الخيوط، والحد الفاصل بين Rust وSlint |
| [ENGINE_TRAIT.md](ENGINE_TRAIT.md) | سمة `PackageEngine` (`tux-prime-package-manager`)، والأنواع المشتركة عند الحدود، وتنفيذات المحركات |
| [MESSAGE_BUS.md](MESSAGE_BUS.md) | كل رسالة، ومَن يرسلها ومَن يستجيب لها |
| [PACKAGE_MODEL.md](PACKAGE_MODEL.md) | الأنواع المشتركة في `tux-abi` ودوال النصوص المساعدة |
| [PACMAN_MANAGER.md](PACMAN_MANAGER.md) | استعلامات pacman، البحث، التفاصيل، وقوائم المثبَّت والتحديثات |
| [APT_SYSTEM.md](APT_SYSTEM.md) | نظرة للمستخدم عن دعم apt: ما يعمل وما لا يعمل، و `TUX_BACKEND=apt`، والبيانات الخاصة بكل خلفية |
| [DNF_SYSTEM.md](DNF_SYSTEM.md) ([العربية](../DOCS_AR/DNF_SYSTEM.md)) | نظرة للمستخدم عن دعم dnf/rpm (beta): ما يعمل وما لا يعمل، و `TUX_BACKEND=dnf`، والبيانات الخاصة بكل خلفية |
| [all_pacman_command_used.md](all_pacman_command_used.md) | كل مواضع pacman، كخريطة لإضافة مُكيّف جديد |
| [all_apt_command_used.md](all_apt_command_used.md) | كل أوامر apt/dpkg وقراءات الملفات وملفات البيانات التي يستخدمها مُكيّف apt |
| [ARABIC_SEARCH.md](ARABIC_SEARCH.md) | توحيد حروف العربية، ومفاتيح البحث، ومطابقة الوصف |
| [TAXONOMY.md](TAXONOMY.md) | القائمة الجانبية: المستودعات، المجموعات/العائلات، فئات AppStream، وبيانات فئات الإضافة |
| [HIDDEN_PACKAGES.md](HIDDEN_PACKAGES.md) | `hidden_packages.json` وكل واجهة يُرشّحها |

## الواجهة والسلوك

| الوثيقة | ما تغطّيه |
|---|---|
| [UI_LAYER.md](UI_LAYER.md) | مكوّنات Slint وحالة الواجهة |
| [LAZY_LOADING.md](LAZY_LOADING.md) | ما الذي يُحمَّل ومتى: أيقونات منطقة العرض، القوائم المقسّمة، ولقطات الشاشة/الأغلفة/التصنيف عند الطلب |
| [Tab_Navigation.md](Tab_Navigation.md) | تبويبات Home / Updates / Installed |
| [Home_Page_Categorization.md](Home_Page_Categorization.md) | أرفف الصفحة الرئيسية المدفوعة بالبيانات |
| [SCREENSHOTS.md](SCREENSHOTS.md) | شريط لقطات الشاشة و`data/pacman/screenshots/` |
| [ICON_FETCHER.md](ICON_FETCHER.md) | مسار الأيقونات والأغلفة |
| [INSTALL_MANAGER.md](INSTALL_MANAGER.md) | معاملات التثبيت والتقدّم |
| [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md) | الفحص قبل التحديث، والحوار ثلاثي الخيارات، ومعاملات الرجع للإصدار الأقدم |
| [Uninstall_Engine.md](Uninstall_Engine.md) | أنماط الإزالة الخمسة |
| [LOGGING.md](LOGGING.md) | مصادر السجلات |

## المحتوى

| الوثيقة | ما تغطّيه |
|---|---|
| [ADDONS_SYSTEM.md](ADDONS_SYSTEM.md) | الإضافات / حزم اللغات المرتبطة بحزمة أم |
| [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md) ([عربي](SCRIPTS_SYSTEM_AR.md)) | حزم الإضافات التفاعلية: صيغة JSON، و`category` / `categories`، والتثبيت/الإزالة، والإيصالات |

## المشروع

| الوثيقة | ما تغطّيه |
|---|---|
| [CONTRIBUTING.md](CONTRIBUTING.md) | البناء، والاتفاقيات، وأين تضيف الأشياء |
| [RELEASING.md](RELEASING.md) | سير عمل الإصدار: حزمة Arch، الأرشيف المحمول و `.deb` |
| [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md) ([English](../DOCS/PORTABLE_LINUX_BUILD.md)) | لماذا البناء المحمول بلا libalpm وبلا glibc حديث، وكيف يُتحقق منه |
