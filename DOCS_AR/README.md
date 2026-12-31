# وثائق Tux Store بالعربية

هذا هو الفهرس العربي الكامل. كل صفحة إنجليزية في [`DOCS/`](../DOCS/) لها ترجمة
عربية هنا بنفس الاسم، والنسخة الإنجليزية هي المرجع عند التعارض.

ابدأ بـ [ARCHITECTURE.md](ARCHITECTURE.md)، ثم اقرأ الصفحات المتعلقة بما تريد
تغييره.

## الأساس

| الوثيقة | ماذا تشرح |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | الملف التنفيذي المضيف، وحدات `.so`، ناقل الرسائل، الخيوط، الحدود بين Rust وSlint |
| [BUILD_CONFIGURATION.md](BUILD_CONFIGURATION.md) | أعلام `build.sh`، ميزة Cargo لكل backend، إثبات غياب backend غير مختار، حالة الواجهات |
| [ENGINE_FAMILIES.md](ENGINE_FAMILIES.md) | عائلات المنظومات، مبدّل المحرك، هيكل PackageKit، مديرو الحزم الثانويون (Flatpak/Snap) |
| [FLATPAK.md](FLATPAK.md) | مخطط تنفيذ دعم Flatpak الأصلي في Tux Store: المدير الثانوي الاختياري، محوّل CLI، AppStream والإضافات، الصلاحيات، EOL/الاستبدال، الناقل والواجهة، التغليف والاختبارات |
| [ENGINE_TRAIT.md](ENGINE_TRAIT.md) | سمة `PackageEngine` (`tux-prime-package-manager`)، الأنواع المشتركة عند الحدود، تنفيذات المحركات |
| [MESSAGE_BUS.md](MESSAGE_BUS.md) | كل رسالة، ومن يرسلها ومن يتفاعل معها |
| [PACKAGE_MODEL.md](PACKAGE_MODEL.md) | الأنواع المشتركة في `tux-abi` ودوال النصوص |
| [PACMAN_MANAGER.md](PACMAN_MANAGER.md) | استعلامات pacman والبحث والتفاصيل وقائمتا المثبّت والتحديثات |
| [APT_SYSTEM.md](APT_SYSTEM.md) | نظرة للمستخدم على دعم apt: ما يعمل، وما لا يعمل، و`TUX_BACKEND=apt` وبيانات كل backend |
| [DNF_SYSTEM.md](DNF_SYSTEM.md) | نظرة للمستخدم على دعم dnf/rpm (بيتا): ما يعمل، وما لا يعمل، و`TUX_BACKEND=dnf` وبيانات كل backend |
| [all_pacman_command_used.md](all_pacman_command_used.md) | كل واجهات pacman، كخريطة لإضافة محرك جديد |
| [all_apt_command_used.md](all_apt_command_used.md) | كل أمر أو ملف تقرأه حزمة apt/dpkg |
| [ARABIC_SEARCH.md](ARABIC_SEARCH.md) | تطبيع الحروف العربية ومفاتيح البحث ومطابقة الوصف |
| [TAXONOMY.md](TAXONOMY.md) | القائمة الجانبية: المستودعات، والمجموعات/العائلات، وفئات AppStream، وبيانات فئات الإضافات |
| [HIDDEN_PACKAGES.md](HIDDEN_PACKAGES.md) | `hidden_packages.json` وكل سطح يخفي الحزم |

## الواجهة والسلوك

| الوثيقة | ماذا تشرح |
|---|---|
| [UI_LAYER.md](UI_LAYER.md) | مكونات Slint وحالة الواجهة، بما فيها صفحة إعدادات المديرين الثانويين |
| [OPEN_CLI.md](OPEN_CLI.md) | روابط `-open-page` العميقة، وأوامر `--settings` / `--set` / `--clear-cache` بلا واجهة |
| [LAZY_LOADING.md](LAZY_LOADING.md) | ما يُحمّل ومتى: أيقونات المنظور، والقوائم المقسّمة، ولقطات الشاشة والأغلفة والتصنيف عند الطلب |
| [MEMORY_GOVERNOR.md](MEMORY_GOVERNOR.md) | ميزانية الذاكرة (RSS) وأي المخابئ تُفرَّغ تحت الضغط |
| [Tab_Navigation.md](Tab_Navigation.md) | تبويبات الرئيسية / التحديثات / المثبّت |
| [Home_Page_Categorization.md](Home_Page_Categorization.md) | أرفف الصفحة الرئيسية المبنية من البيانات |
| [SCREENSHOTS.md](SCREENSHOTS.md) | منزلق لقطات الشاشة و`data/pacman/screenshots/` |
| [ICON_FETCHER.md](ICON_FETCHER.md) | مسار الأيقونات والأغلفة |
| [INSTALL_MANAGER.md](INSTALL_MANAGER.md) | معاملات التثبيت والتقدم |
| [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md) | فحص ما قبل التحديث وحوار الخيارات الثلاثة ومعاملات التخفيض |
| [Uninstall_Engine.md](Uninstall_Engine.md) | أوضاع الإزالة الخمسة |
| [LOGGING.md](LOGGING.md) | مخرجات السجل |

## المحتوى

| الوثيقة | ماذا تشرح |
|---|---|
| [ADDONS_SYSTEM.md](ADDONS_SYSTEM.md) | الإضافات وحزم اللغة المرتبطة بحزمة أب |
| [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md) | حزم الإضافات التفاعلية: صيغة JSON، و`category` / `categories`، والتثبيت والإزالة والإيصالات |
| [ADDON_REPOS.md](ADDON_REPOS.md) | مستودعات الإضافات: صيغة JSON، والعضوية عبر `repo`، وكيف يضيفها `tux-prime-package-manager` إلى قسم المستودعات |
| [SCRIPTS_SYSTEM_AR.md](SCRIPTS_SYSTEM_AR.md) | ملخص عربي لنظام السكربتات |

## المشروع

| الوثيقة | ماذا تشرح |
|---|---|
| [CONTRIBUTING.md](CONTRIBUTING.md) | البناء والعادات وأين تضيف الأشياء |
| [RELEASING.md](RELEASING.md) | سير الإصدار: حزمة Arch وtar.gz المحمول و.deb |
| [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md) | لماذا لا يحتوي البناء المحمول على libalpm أو glibc أحدث، وكيف يُتحقق منه |
