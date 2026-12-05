> ترجمة عربية لملف [DOCS/SCRIPTS_SYSTEM.md](../DOCS/SCRIPTS_SYSTEM.md). تبقى الأوامر والمسارات وأسماء الأنواع والرسائل كما هي.

# السكربتات (حزم الإضافات التفاعلية)

الملفات: `data/scripts/*.json`, `crates/tux-abi/src/script.rs` (الصيغة والتحقق), `crates/tux-abi/src/receipt.rs` (سجلات التثبيت), `crates/tux-script/` (المحرك)

السكربت (Script) هو حزمة ليست في pacman: يعرضها Tux Store كما أي تطبيق آخر (البحث، رفّ الصفحة الرئيسية، صفحات التصنيفات التي تختار الانضمام إليها، وصفحتها الخاصة)، لكن الضغط على **Install** يشغّل تدفّقًا موجّهًا صغيرًا يصفه **ملف JSON واحد**. ويمكن للملف نفسه أن يصف لاحقًا كيفية **إزالتها**.

> لا شيء مُثبَّت بصلابة (hard-coded): لإضافة حزمة إضافية جديدة ما عليك إلا وضع ملف JSON في مجلد. لا كتابة Rust، ولا إعادة بناء.

## 1. أين توضع الملفات

| المجلد | مَن يملكه | مستوى الثقة |
|---|---|---|
| `data/scripts/` (يُثبَّت كـ `/usr/share/tux-store/scripts/`) | يُشحن مع المتجر | موثوق |
| `~/.config/tux-store/scripts/` | المستخدم | **غير موثوق**: يسرد المتجر كل أمر يحتاج صلاحيات المدير ويطلب التأكيد قبل تشغيله |

القواعد:

- سكربت واحد = ملف `*.json` واحد مباشرة داخل المجلد (المجلدات الفرعية **لا** تُفحص).
- أول سكربت يحمل `id` معيّنًا هو الذي يُعتمد؛ لا يمكن لملف المستخدم أن يحل محل سكربت مُشحون مع المتجر.
- الملف الذي يفشل في التحقق من الصحة **يُتجاهل ويُسجَّل** (شغّل بـ `TUX_LOG=debug` أو `warn` لمعرفة السبب). ويواصل المتجر تشغيله.
- الحد الأقصى لحجم الملف 512 KiB، و200 خطوة كحد أقصى، و64 أمرًا لكل خطوة `run`، و40 خيارًا لكل `choice`.
- الأيقونات المُشار إليها بـ `"file"` يجب أن تكون **في نفس مجلد ملف JSON** (`data/scripts/my-tool-id-1.svg`).

### اسم الملف و `id`

سمِّ الملف باسم الـ id: `my-tool-id-1.json`. يجب أن يتكوّن `id` من أحرف صغيرة وأرقام و`- _ . +` فقط. هو مفتاح سجل التثبيت، لذا **لا تغيّره أبدًا** بعد نشر السكربت.

## 2. سكربت بسيط

```json
{
  "schema": 2,
  "package_manager": "pacman",
  "id": "hello-id-1",
  "title": "Hello",
  "description": "A harmless demo.",
  "version": "1.0",
  "author": "You",
  "keywords": ["hello", "demo"],
  "show_on_home": true,
  "category": "utilities",
  "start": "welcome",
  "uninstall": "un_done",
  "steps": {
    "welcome": {
      "type": "dialog",
      "title": "Hello!",
      "message": "Install the demo?",
      "buttons": [
        { "label": "Install", "style": "primary", "goto": "work" },
        { "label": "Cancel", "exit": true }
      ]
    },
    "work": {
      "type": "run",
      "title": "Working…",
      "commands": [
        { "label": "Creating a file", "shell": "mkdir -p \"$HOME/.local/share/hello\" && echo hi > \"$HOME/.local/share/hello/hi.txt\"", "percent": 90 }
      ],
      "on_success": "remember"
    },
    "remember": { "type": "record", "files": ["~/.local/share/hello"], "next": "done" },
    "done": { "type": "finish", "title": "Done", "message": "Installed.", "mark": "installed" },

    "un_done": { "type": "finish", "title": "Nothing to do", "mark": "uninstalled" }
  }
}
```

## 3. المفاتيح على المستوى الأعلى

| المفتاح | مطلوب | المعنى |
|---|---|---|
| `schema` | نعم | `2` (ملفات الإصدار `1` تُحمَّل ما زالت، لكنها لا تحتوي على `info` / `icon` / `percent`) |
| `package_manager` | لا | المدير(ون) الذي تعمل معه الإضافة: `"pacman"` أو `"apt"` أو `"dnf"` أو `"any"`، أو قائمة تصل إلى ثلاثة. الغياب = `"pacman"`؛ انظر *مديرو الحزم* أدناه |
| `id` | نعم | معرّف فريد، انظر أعلاه |
| `title` | نعم | الاسم المعروض على البطاقة والصفحة |
| `description` | لا | جملة أو جملتان؛ يطابقها البحث أيضًا (بما في ذلك تبديلات حروف العربية) |
| `version` | لا | نص، **أو** كائن أمر (انظر *القيم الديناميكية*) |
| `author` | لا | يُعرض في "About this add-on package" |
| `keywords` | لا | كلمات بحث إضافية (أي لغة: `"فلاشة"` تعمل) |
| `show_on_home` | لا | يسردها في رفّ الصفحة الرئيسية "Tools & Scripts" |
| `category` | لا | معرّف أو عنوان فئة AppStream (`utilities`, `developer-tools`, `games`, …). يسردها أيضًا في صفحة **التصنيفات** تلك |
| `categories` | لا | كل الفئات التي تنتمي إليها، كقائمة: معرّفات/عناوين AppStream و/أو معرّفات فئات الإضافة المخصّصة (`["artcraft", "graphics"]`). تُدمج مع `category` |
| `top_button` | لا | زر رابط في الزاوية العلوية اليمنى من نافذة التشغيل، انظر *الزر العلوي* أدناه |
| `info` | لا | `download_mb`, `extracted_mb`, `installed_mb`, `note` (أرقام، أو كائنات أوامر) |
| `icon` | لا | مصدر واحد أو قائمة تُجرَّب بالترتيب: `{"file": "x.svg"}`, `{"theme": "nvidia"}`, `{"url": "https://…png"}` |
| `vars` | لا | متغيرات أولية (`{"gpu_model": "unknown"}`) |
| `start` | نعم | اسم أول خطوة في تدفّق **التثبيت** |
| `uninstall` | لا | اسم أول خطوة في تدفّق **الإزالة**. بدونه لا يظهر زر Uninstall أبدًا |
| `steps` | نعم | آلة الحالة: `{ "step_name": { "type": …, … } }` |

**المفاتيح غير المعروفة تُعدّ خطأً.** يُرفض خطأ إملائي مثل `on_succes` بدلًا من تغيير السلوك بصمت. يجب أن يُشير كلّ من `goto` / `next` / `on_success` / `on_failure` إلى خطوة موجودة.

### الزر العلوي

يضع `top_button` زر رابط صغيرًا في الزاوية العلوية اليمنى من نافذة تشغيل الإضافة، ليتمكن المستخدم من فتح الوثائق أثناء تشغيل السكربت. ويظهر في كل شاشات تدفّقي التثبيت والإزالة.

```json
"top_button": {
  "label": "Arch Wiki - NVIDIA",
  "url": "https://wiki.archlinux.org/title/NVIDIA",
  "icon": "external-link",
  "position": "top-right"
}
```

- `label`: من 1 إلى 40 حرفًا، دون أحرف تحكّم.
- `url`: `http://` أو `https://` فقط، دون مسافات بيضاء. الضغط عليه يفتحه في المتصفح الافتراضي (`xdg-open`)؛ وأي مخطط آخر يجعل الملف يفشل في التحقق من الصحة.
- `icon` و`position` اختياريان، ولا يقبلان حاليًا سوى `"external-link"` و`"top-right"`.
- بدون `top_button` تُرسم النافذة كما كانت تمامًا.

المتاجر الأقدم من 0.17.0 ترفض المفتاح غير المعروف `top_button`، كما تفعل مع أي مفتاح أُضيف بعد إصدارها.

### مديرو الحزم

يعلن السكربت عن مدير الحزم (أو المدراء) التي يمكن استخدامه معها. ويقارن المتجر ذلك بالخلفية (backend) التي يختارها `tux-backend` (متغير البيئة `TUX_BACKEND` أولًا، وإلا يُكتشف المدير من النظام). لا تُعرض الإضافات المطابقة إلا في البحث والصفحة الرئيسية والتصنيفات، ولا يمكن بدء أو تقييم سوى الإضافات المطابقة.

```json
"package_manager": "pacman"
```

```json
"package_manager": ["pacman", "apt", "dnf"]
```

القيم:

| القيمة | تُعرض عندما تكون الخلفية |
|---|---|
| `"pacman"` | `pacman` أو `libalpm` (محركا Arch) |
| `"apt"` | `apt` |
| `"dnf"` | `dnf` |
| `"any"` | كل خلفية معروفة (`pacman`, `libalpm`, `apt`, `dnf`, `zypper`, `nix`) |

القواعد:

- سلسلة واحدة أو قائمة من **1 إلى 3** مدراء؛ تُرفض التكرارات وأكثر من ثلاثة. وتُستخدم `"any"` وحدها (لا يمكن دمجها مع مدير مُسمًى).
- الملف الذي لا يحتوي `package_manager` يعني `"pacman"`، لذا تستمر السكربتات المكتوبة قبل 0.18.0 في العمل على Arch.
- `zypper` و`nix` خلفيتان معروفتان لكن لا توجد إضافات مُشحونة لهما؛ يمكن للسكربت أن يختارهما باستخدام `"any"`.
- مع `TUX_BACKEND=zypper` أو `TUX_BACKEND=nix` تكون عروض الحزم فارغة (لا يوجد مكيّف zypper/nix بعد)، لكن المتجر لم يعد يعرض نافذة ميتة: يعرض **فقط** سكربتات الإضافات المستقلة التي يطابق `package_manager` الخاص بها الخلفية — أي `"any"` (أو `"zypper"` / `"nix"` على التوالي). صفحاتها وأيقوناتها ولقطاتها وتدفّقا تثبيتها وإزالتها تعمل كلها لأنها لا تحتاج سوى ملف JSON ومجلدها الخاص. مع `apt` و`dnf` لا ينطبق هذا: لكلٍّ منهما مكيّف حزم حقيقي يقدّم عروض الحزم.
- يتحقق المحرك أيضًا من هذا الحقل: لا يمكن تشغيل معرّف غير مطابق حتى لو كانت صفحة قديمة ما زالت تحتفظ به.

المتاجر الأقدم من 0.18.0 ترفض المفتاح غير المعروف `package_manager`، كما تفعل مع أي مفتاح أُضيف بعد إصدارها.

### الصفحة الرئيسية والتصنيفات

`show_on_home` والتصنيفات مستقلان:

- `show_on_home: true` يضيف الإضافة إلى رفّ **Add-on packages** في الصفحة الرئيسية.
- `category: "utilities"` يضيفها إلى صفحة **التصنيفات ← Utilities**، حتى لو كان `show_on_home` مساويًا `false`.
- `categories: ["artcraft", "graphics"]` يضيفها إلى **كل** صفحة مُدرجة دفعة واحدة. ولا يزال `category` المفرد يعمل ويُدمج مع القائمة، لذا يمكن استخدام المفتاحين في الملف نفسه.
- بدون أي من هذه المفاتيح تظل الإضافة قابلة للعثور عليها عبر البحث، ويمكن الوصول إليها من صفحتها الخاصة.

```json
{
  "category": "graphics",
  "categories": ["artcraft"]
}
```

يُدرج المثال أعلاه الإضافة في **الرسوم والتصوير** (AppStream) وفي **ArtCraft** (الفئة المخصّصة في `data/pacman/addon_categories/artcraft/`). يُحافظ على ترتيب الأسماء، وتُتجاهل الأسماء المكررة، والحد الأقصى 16.

يقبل `category` / `categories`:

- **معرّف** فئة AppStream أو **عنوانها** المعروض — تُتجاهل حالة الأحرف والمسافات و`&` و`_` و`-` (`graphics`, `Graphics & Photography`, `raw:Graphics`);
- **معرّف أو عنوان فئة إضافة مخصّصة** — اسم المجلد تحت `data/pacman/addon_categories/` أو `title` الخاص به (`artcraft`, `ArtCraft`).

معرّفات AppStream الشائعة:

| المعرّف | الفئة |
|---|---|
| `audio-video` | الصوت والفيديو |
| `developer-tools` | أدوات التطوير |
| `education` | التعليم |
| `games` | الألعاب |
| `graphics` | الرسوم والتصوير |
| `office` | المكتب |
| `science` | العلوم |
| `communication` | الاتصال والأخبار |
| `utilities` | الأدوات المساعدة |

الاسم غير المعروف يُسجَّل كتحذير ويُتجاهل؛ وتبقى الإضافة ظاهرة في بقية التصنيفات التي ذكرتها، وفي الصفحة الرئيسية، وفي البحث. يجب أن تكون فئة AppStream موجودة على جهاز المستخدم (مثلًا تكون غائبة عندما يكون AppStream نفسه غائبًا)، بينما تُشحن فئة الإضافة المخصّصة مع المتجر. وتفوز الفئة المخصّصة إذا كان لها نفس معرّف أو عنوان فئة AppStream.

تعرض صفحة التصنيفات الإضافة كما أي حزمة، بعنوانها ووصفها وإصدارها وحالتها من حيث التثبيت؛ والضغط عليها يفتح صفحة الإضافة. انظر [TAXONOMY.md](TAXONOMY.md#add-on-packages-in-categories) و[TAXONOMY.md](TAXONOMY.md#custom-add-on-categories).

المتاجر الأقدم من 0.15.0 ترفض المفتاحين غير المعروفين `category` / `categories`، كما تفعل مع أي مفتاح أُضيف بعد إصدارها.

## 4. المتغيرات

- تُعلَن في `vars`، وتُعيَّن عبر `choice` (بـ `store_as`) و`check` (بـ `capture`) و`set` و`record` و`set` الخاص بالأزرار.
- الأسماء: تبدأ بحرف صغير، ثم أحرف صغيرة وأرقام و`_` (بحد أقصى 48 حرفًا).
- في **نصوص** JSON (العناوين، الرسائل، عناصر `argv`، الشروط) اكتب `${name}`. والمتغير غير المعروف فارغ. و`$$` هو حرف `$` حرفيًا.
- في **نصوص shell** لا يُستبدل `${name}` عمدًا. تصل القيمة كمتغير بيئة باسم `TUX_VAR_NAME` (بحروف كبيرة). ضعها دائمًا بين علامتي تنصيص: `"$TUX_VAR_NAME"`. بهذه الطريقة لا يمكن لقيمة أن تغيّر بنية الأمر أبدًا.
- المتغيرات الأكبر من 8 KiB لا تُصدَّر إلى الأوامر.
- يملأ المحرك بعضها عنك: `script_id`، وبعد فشل أمر `last_failed` (تسميته) و`last_exit_code` و`last_output` (آخر 2000 حرف).

### الشروط (`when`)

يجب تحقّق كل الأجزاء الموجودة (AND). تُقارن المتغيرات غير المعيّنة بـ `""`. وتُستبدل المعاملات بقيمها.

```json
{ "var": "driver", "eq": "open" }
{ "var": "driver", "ne": "${gpu_branch}" }
{ "var": "gpu_branch", "one_of": ["470xx", "390xx"] }
{ "all": [ {…}, {…} ] }   { "any": [ {…}, {…} ] }   { "not": {…} }
```

## 5. أنواع الخطوات

كل خطوة لها `"type"`. وتقبل الحقول النصية سلسلةً **أو مصفوفة أسطر** (تُضمّ بـ `\n`)، وهي الطريقة التي تكتب بها رسائل طويلة وأكواد shell متعددة الأسطر داخل JSON.

### `dialog` — رسالة بأزرار
```json
{ "type": "dialog", "title": "…", "message": ["line 1", "line 2"], "tone": "info",
  "buttons": [ { "label": "Continue", "style": "primary", "goto": "next_step" },
               { "label": "Cancel", "exit": true } ] }
```
`tone`: `info` (الافتراضي) · `warning` · `error` · `success`. `style`: `primary` · `secondary` (الافتراضي) · `danger`. يحتاج الزر إلى **واحد فقط** من `goto` أو `exit` (ينهي السكربت). قد يحمل أيضًا `"set": {"var": "value"}`.

### `choice` — اختيار خيار واحد
```json
{ "type": "choice", "title": "Pick", "store_as": "flavour", "default": "${suggested}", "next": "confirm",
  "continue_label": "Continue",
  "options": [ { "value": "a", "label": "Option A", "hint": "Explains A.",
                 "notes": [ { "when": {"var": "suggested", "eq": "a"}, "text": "✔ Recommended" } ],
                 "visible_if": { "var": "advanced", "eq": "yes" },
                 "set": { "pkgs": "foo bar" }, "goto": "special_step" } ],
  "buttons": [ { "label": "Back", "goto": "welcome" } ] }
```
القيمة `value` المُختارة تذهب إلى `store_as`. يُطبَّق `set` الخاص بالخيار عند اختياره، ويتقدّم `goto` الخاص به على `next`. يجب أن تكون القيم فريدة وغير فارغة.

### `check` — أمر صامت
```json
{ "type": "check", "command": { "label": "Looking for yay…", "shell": "command -v yay >/dev/null 2>&1" },
  "capture": "result", "on_success": "ok_step", "on_failure": "fail_step" }
```
رمز الخروج 0 يعني النجاح. يعمل **بصمت، ودون صلاحيات root أبدًا**، بمهلة افتراضية 20 ثانية. يخزّن `capture` المخرج القياسي بعد تقليمه في متغير **حتى عند الفشل**. والأسلوب الذي تستخدمه السكربتات المُشحونة: اطبع نص خطأ و`exit 0`، ثم تفرّع بـ `branch` على `capture != ""`.

### `run` — أوامر ظاهرة مع شريط تقدّم
```json
{ "type": "run", "title": "Installing…", "message": "Please wait.",
  "commands": [ { "label": "Installing build tools", "shell": ["pacman -S --needed --noconfirm base-devel"],
                  "root": true, "weight": 2, "expected_secs": 40, "percent": 30 } ],
  "on_success": "next_step", "on_failure": "install_failed", "echo": false }
```
- للأمر **واحد فقط** من `shell` (يُشغَّل بـ `sh -c`) أو `argv` (برنامج ووسائطه، دون shell، مع السماح بـ `${var}`).
- `root: true` يشغّله عبر **pkexec** (تظهر polkit نافذة كلمة المرور). لا يمكن للأوامر غير `run` أن تعمل بصلاحيات root.
- `when` يتخطّى أمرًا؛ و`ignore_failure` يواصل بعد الفشل؛ و`timeout_secs` يقتله؛ و`env` يضيف متغيرات بيئة.
- التقدّم: `weight` (النسبة النسبية)، `expected_secs` (يشكّل شكل الشريط)، `percent` (قيمة مطلقة من 0 إلى 100 بعد انتهاء هذا الأمر — ويعمل أيضًا عبر عدة خطوات `run`).
- بدون `on_failure` تظهر شاشة خطأ عامة. و`echo: true` يطبع المخرج أيضًا في الطرفية التي شُغّل منها المتجر (مفيد أثناء التطوير).

### `branch` — اتخاذ قرار
```json
{ "type": "branch", "cases": [ { "when": {"var": "err", "ne": ""}, "goto": "failed" } ], "default": "continue" }
```
أول حالة مطابقة تفوز.

### `set` — تعيين متغيرات
`{ "type": "set", "vars": { "msg": "text ${other}" }, "next": "step" }`

### `print` — الكتابة في الطرفية التي شُغّل منها المتجر
`{ "type": "print", "text": "debug ${var}", "next": "step" }`

### `record` — تسجيل ما فعلته عملية التثبيت (**سجل التثبيت**، انظر §7)
```json
{ "type": "record", "set": { "installed_driver": "${driver}" },
  "packages": ["${driver_packages}"], "files": ["~/.local/share/ventoy", "/opt/thing"], "next": "done" }
```

### `finish` — إنهاء التدفق
```json
{ "type": "finish", "title": "Installation Complete", "message": "…", "success": true, "button": "Close", "mark": "installed" }
```
يخبر `mark` المتجر بما تعنيه هذه النهاية: `"installed"` يكتب السجل المكتمل، و`"uninstalled"` يحذفه. وبدون `mark` يبقى السجل كما هو.

## 6. التثبيت والإزالة

### تدفّق التثبيت
1. يفتح المستخدم صفحة الإضافة ويضغط **Install**. يبدأ المحرك من `start`.
2. السكربت القادم من مجلد المستخدم يُظهر أولًا **شاشة ثقة** تعرض كل أمر يطلب صلاحيات المدير؛ ولا يُشغَّل شيء قبل موافقة المستخدم.
3. الشكل المعتاد: `dialog` (شرح) ← `check` (الأدوات/الشبكة/المساحة الحرة) ← `choice` (الخيارات) ← `dialog` (تأكيد) ← `run` (التنفيذ) ← `check` (التحقق) ← `record` ← `finish` مع `"mark": "installed"`.
4. ضع خطوة **`record` بعد نجاح الأوامر**، مباشرة قبل `finish`. وبهذا لا يدّعي السجل أن شيئًا لم يُنجز قد تم.

### تدفّق الإزالة
1. لا تُظهر الصفحة زر **Uninstall** إلا إذا كان السكربت يحتوي `uninstall` **و** كان هناك سجل تثبيت.
2. يبدأ المحرك من خطوة `uninstall`. ويرى السجل كمتغيرات:
   - كل متغير اختاره المستخدم أثناء التثبيت (`driver`, …) وكل قيمة `record.set`،
   - `${installed_version}`,
   - `${recorded_packages}` — حزم pacman المُسجَّلة متصلة بمسافات (استخدم `$TUX_VAR_RECORDED_PACKAGES` في shell)،
   - `${recorded_files}` — الملفات المُسجَّلة، ملف في كل سطر (`$TUX_VAR_RECORDED_FILES`).
3. الشكل المعتاد: `dialog` (ما الذي سيُحذف، مع زر `danger`) ← `check` اختياري (هل pacman مقفل؟ هل pkexec موجود؟) ← `run` (الحذف) ← `finish` مع `"mark": "uninstalled"`.
4. الوصول إلى `finish` مع `"mark": "uninstalled"` يحذف السجل. وإذا فشل الحذف **لا تضع mark** — فيبقى السجل ليتمكن المستخدم من المحاولة مرة أخرى.

مقاطع حذف آمنة (السكربتات المُشحونة تستخدم هذه بالضبط):

```sh
# files: only inside $HOME
printf '%s\n' "$TUX_VAR_RECORDED_FILES" | while IFS= read -r f; do
  case "$f" in "$HOME"/*) rm -rf -- "$f"; echo "removed $f" ;; *) echo "skipped $f" ;; esac
done

# packages: only those still installed (run with "root": true)
inst=""; for p in $TUX_VAR_RECORDED_PACKAGES; do pacman -Qq "$p" >/dev/null 2>&1 && inst="$inst $p"; done
[ -n "$inst" ] && pacman -Rns --noconfirm $inst
```

## 7. سجلات التثبيت ("البصمات" / الإيصالات)

السجل ملف JSON صغير يكتبه المحرك: `~/.local/share/tux-store/addons/<id>.json` (مع احترام `$XDG_DATA_HOME`). هو الذي يجعل الصفحة تقول **Installed**، وهو الذي تقرأه خطوات الإزالة.

```json
{
  "id": "ventoy-installer-id-1",
  "title": "Install Ventoy",
  "script_version": "",
  "installed_version": "v1.0.99",
  "installed_at": 1793722337,
  "complete": true,
  "vars": { "ventoy_version": "v1.0.99" },
  "values": { "installed_driver": "open" },
  "packages": ["nvidia-open-dkms"],
  "files": ["/home/me/.local/share/ventoy"]
}
```

| الحقل | مَن يكتبه | المعنى |
|---|---|---|
| `complete` | `finish` + `mark: installed` | `false` عندما يكون التثبيت جزئيًا فقط (نُفّذت خطوة `record` لكن التدفق لم يكتمل) |
| `installed_at` | `mark: installed` | ثوانٍ Unix |
| `installed_version` | `mark: installed` | المتغير `installed_version` إن لم يكن فارغًا (التقطه بـ `check`)، وإلا إصدار السكربت المكتوب `version` |
| `vars` | `record` / `mark: installed` | لقطة لاختيارات المستخدم (تُستبعد المتغيرات الداخلية `last_*` و`recorded_*` و`script_id`) |
| `values` | `record.set` | القيم التي طلبتَ تذكرها |
| `packages` | `record.packages` | حزم pacman؛ يجب أن تكون كل كلمة اسم حزمة صالحًا، وتُتجاهل التكرارات |
| `files` | `record.files` | مسارات مطلقة أو `~/…`؛ يُرفض `..` و`/`، و**يتوقف التثبيت بخطأ** عند مسار سيئ |

ملاحظات:

- يمكنك استخدام عدة خطوات `record` (مثلًا بعد كل مرحلة)؛ فتتراكم.
- يُكتب الملف ذريًا (atomically)، لذا لا يترك انهيارٌ سجلًا ناقصًا.
- حذف ملف JSON يدويًا يجعل المتجر ينسى التثبيت (وتظهر الصفحة **Install** مجددًا).
- المعرّفات مُتحقَّق من صحتها، لذا لا يمكن كتابة سجل خارج مجلده أبدًا.

## 8. القيم الديناميكية (`version`, `info`)

يمكن أن يكون `version` وأحجام `info` الثلاثة قيمةً عادية **أو** أمرًا يطبعها:

```json
"version": { "label": "Latest version", "shell": ["pacman -Si nvidia-utils | awk '/^Version/ {print $3; exit}'"] },
"info": { "download_mb": { "label": "Download size", "shell": "echo 15" }, "installed_mb": 50, "extracted_mb": 50,
          "note": "Shown under the sizes." }
```

يعمل الأمر بصمت، دون صلاحيات root، مع تحديد زمني؛ ويُستخدم **آخر سطر غير فارغ** من مخرجه (أما الأحجام فأول رقم في ذلك السطر، يُقرَّب للأعلى، بالميجابايت). سكربتات مجلد المستخدم لا تشغّل هذه إلا بعد أن يضغط المستخدم زر "Calculate".

## 9. فحص سكربت: `--check-script`

```bash
tux-store --check-script ~/.config/tux-store/scripts/my-tool-id-1.json
```

يستخدم محمّل المتجر نفسه، لذا تعني كلمة *صالح* هنا أن المتجر سيحمّله. وعند وجود مشكلة يطبع السبب وتلميحًا (مفتاح مكتوب خطأ، مفتاح ناقص، نوع خطوة غير معروف، JSON مكسور) ويخرج برمز 1. وإذا كان الملف صالحًا يعرض أيضًا تحذيرات: خطوات لا يصل إليها شيء، وغياب `finish` مع `"mark": "installed"` / `"uninstalled"`، وغياب `uninstall`، وإزالة بلا أي خطوة `record` في تدفق التثبيت، ونقص الوصف/الكلمات المفتاحية، وملف أيقونة ليس بجانب JSON، وقائمة الأوامر التي تطلب صلاحيات المدير.

## 10. قائمة تحقق قبل نشر السكربت

1. `uninstall` يشير إلى خطوة وينتهي التدفق بـ `"mark": "uninstalled"`.
2. كل ما تنشئه عملية التثبيت مُدرج في خطوة `record` (`files` / `packages`).
3. كل أمر `root` له مبرر؛ ولا تستخدم الفحوص `root` أبدًا.
4. متغيرات shell تُستخدم كـ `"$TUX_VAR_X"` (بين علامتي تنصيص)، ولا تُنسخ داخل الأمر.
5. كل مسار فشل ينتهي بـ `dialog` مع `"tone": "error"` وزر `Close`.
6. شغّله: `TUX_LOG=debug ./target/debug/tux-store`، افتح الصفحة، ثبّت، أزل، وتحقق من `~/.local/share/tux-store/addons/`.
7. إذا كان يجب أن يظهر في التصنيفات، أضف `category` أو `categories` صالحًا وتحقق من تلك الصفحة؛ إذ يظهر هناك حتى لو كان `show_on_home` مساويًا `false`.
8. الملفات المُشحونة نماذج جيدة: `multimedia-codecs-id-1.json` (اختيار، كشف "الناقص فقط"، تسجيل الحزم الجديدة فقط، إزالة آمنة لكل حزمة على حدة)، و`hello-test-id-2.json` (كل أنواع الخطوات)، و`ventoy-installer-id-1.json` (Ventoy: تنزيل + فك + اختصار + إزالة تعتمد على الملفات)، و`nvidia-drivers-id-1.json` (فحوص واختيارات وصلاحيات root وإزالة تعتمد على الحزم).

## لقطات الشاشة (0.10.0)

مفتاح اختياري على المستوى الأعلى، يُعرض كشريط لقطات الشاشة في صفحة السكربت:

```json
"screenshots": [ { "file": "my-script-id-1.png" }, { "url": "https://raw.githubusercontent.com/me/repo/main/2.png" } ]
```

لكل عنصر **واحد فقط** من `file` (اسم `.png`/`.jpg`/`.jpeg` مجرّد بجانب JSON) أو `url` (`https://` على مضيف موثوق). الحد الأقصى 12، ويُحافظ على الترتيب. التفاصيل: `SCREENSHOTS.md`. المتاجر الأقدم من 0.10.0 ترفض المفتاح، كما أي مفتاح غير معروف.

## مربعات الاختيار وصور الخيارات والتقدّم الحقيقي والسجلات (0.11)

**مربعات الاختيار.** الخيار `choice` مع `"multiple": true` يعرض مربعات اختيار. يستقبل `store_as` كل قيمة `value` مُعلَّمة متصلة بمسافات، بترتيب الخيارات (`for x in $TUX_VAR_EXTRAS; do …; done`). و`default` قائمة قيم مفصولة بمسافات تُعلَّم عند البدء، و`min_select` (الافتراضي 0) هو عدد ما يجب تعليمه للمتابعة. يجب ألا تحتوي القيم على مسافات بيضاء، ولا يمكن للخيارات أن تحمل `goto` في الاختيار المتعدد. يُطبَّق `set` لكل خيار مُعلَّم. أما اختيار زر الراديو فلم يتغيّر.

**صور الخيارات.** أي خيار (زر راديو أو مربع اختيار) قد يحمل `"icon"`، بنفس مصادر أيقونة الإضافة: `{"file": "x.svg"}` (بجانب JSON)، أو `{"theme": "firefox"}`، أو `{"url": "https://…png"}`، أو قائمة تُجرَّب بالترتيب.

**شريط التقدّم.** `percent` تراكمي على مستوى الإضافة كلها (مثلًا 50 ثم 90 ثم 100)، وتظهر تسمية الأمر الجاري تشغيله بجانب الشريط. وداخل الأمر يمكن للشريط أن يتبع التقدّم الحقيقي بدلًا من الزحف البطيء:
- `"progress": "percent"` يقرأ آخر `NN%` من مخرج الأمر (`curl -#`, `wget`, `rsync --info=progress2`)؛
- أي أمر يمكنه طباعة `TUX_PROGRESS=NN` (من 0 إلى 100)؛ ويُخفى ذلك السطر.

ثم يتحرك الشريط من `percent` السابق إلى `percent` هذا الأمر وينتهي عنده تمامًا.

**السجلات.** كل عملية تثبيت أو إزالة تشغّل أمرًا أو تفشل تحفظ ما ظهر في الكونسول (مع إزالة الألوان وطيّ مؤشرات التقدّم) في `~/.local/state/tux-store/logs/tux-store-<HH-MM-SS>-<YYYY-MM-DD>-<add-on title>.log` (مع احترام `$XDG_STATE_HOME`). ويُعرض المسار على الشاشة الأخيرة وفي الكونسول.

## ملفات سكربت في مجلد (بدلًا من bash داخل JSON)

ضع مجلدًا باسم JSON نفسه **دون `.json`** بجانبه:

```
data/scripts/nvidia-drivers-id-1.json
data/scripts/nvidia-drivers-id-1/nvidia-install.sh
data/scripts/nvidia-drivers-id-1/detect.py
```

يُسمّي الأمر عندئذٍ اسم الملف فقط:

```json
{ "label": "Installing the driver", "script": "nvidia-install.sh", "root": true,
  "args": ["--branch", "${driver}", "@{extras}"], "progress": "percent", "percent": 80 }
```

- المتجر يجد المجلد بنفسه؛ و`script` اسم ملف مجرّد (بلا `/`). يعمل في خطوتَي `run` و`check` وفي أوامر `version`/`info`.
- يجب أن يبدأ الملف بـ `#!` (`#!/bin/bash`, `#!/usr/bin/env python3`, …). ولا يشترط أن يكون قابلًا للتنفيذ.
- `args`: `"${var}"` وسيطة واحدة؛ والعنصر الذي يساوي تمامًا `"@{var}"` يتحوّل إلى وسيطة واحدة لكل كلمة مفصولة بمسافات، وهذا ما يخزّنه اختيار `multiple`. والمتغيرات موجودة أيضًا في البيئة كـ `$TUX_VAR_<NAME>`، و`$TUX_ADDON_DIR` هو المجلد (لاستدعاء الملفات المجاورة).
- `root` و`when` و`ignore_failure` و`timeout_secs` و`percent` و`progress` و`TUX_PROGRESS=NN` والسجل كلها تعمل تمامًا كما مع `shell`/`argv`. ولا يمكن لرابط رمزي أن يخرج من المجلد.
- `tux-store --check-script` يحذّر من ملف ناقص أو سطر `#!` ناقص. وإضافات المستخدم: ضع المجلد في `~/.config/tux-store/scripts/` بجانب JSON.

> **كل الإضافات المُشحونة تستخدم هذا التخطيط.** لكل `data/scripts/<name>.json` مجلد `data/scripts/<name>/` يحوي ملفات `.sh` الخاصة به؛ ولا يسرد JSON سوى الخطوات والاختيارات وأسماء الملفات. والمجلد مُسمًّى على اسم ملف JSON (لا الـ `id`).
>
> **طلب معلومات من سكربت.** يمكن لخطوة `check` صامتة استدعاء سكربت بوسائط وعرض النتيجة للمستخدم قبل تثبيت أي شيء:
> `{"type":"check","command":{"script":"query.sh","args":["latest","${tool}"]},"capture":"latest","on_success":"confirm","on_failure":"error"}` — ثم استخدم `${latest}` في الحوار التالي (`"Latest Laravel: ${latest}"`). لا تعمل الفحوص بصلاحيات root أبدًا، وتقتصر افتراضيًا على 20 ثانية (`timeout_secs`).
