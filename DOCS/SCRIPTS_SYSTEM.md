# Scripts (Interactive Add-on Packages)

Files: `data/scripts/*.json`, `crates/tux-abi/src/script.rs` (format + validation), `crates/tux-abi/src/receipt.rs` (install records), `crates/tux-script/` (engine)

A **script** is a package that is not in pacman: Tux Store shows it like any other app (search, Home shelf, the Categories pages it opts into, its own page), but pressing **Install** runs a small guided flow described by **one JSON file**. The same file can describe how to **uninstall** it later and, optionally, how to **update** it.

> Nothing is hard-coded: to add a new add-on package you only drop a JSON file in a folder. No Rust, no rebuild.

## 1. Where the files go

| Folder | Who owns it | Trust |
|---|---|---|
| `data/scripts/` (installed as `/usr/share/tux-store/scripts/`) | shipped with the store | trusted |
| `~/.config/tux-store/scripts/` | the user | **not trusted**: the store lists every administrator command and asks for confirmation before running it |

Rules:

- One script = one `*.json` file directly inside the folder (sub-folders are **not** scanned).
- The first script with a given `id` wins; a user file can never replace a shipped script.
- A file that fails validation is **skipped and logged** (run with `TUX_LOG=debug` or `warn` to see why). The store keeps starting.
- Maximum file size 512 KiB, at most 200 steps, 64 commands per `run` step, 40 options per `choice`.
- Icons referenced with `"file"` must sit **in the same folder as the JSON** (`data/scripts/my-tool-id-1.svg`).

### File name and `id`

Name the file after the id: `my-tool-id-1.json`. The `id` must be lowercase letters, digits and `- _ . +` only. It is the key of the install record, so **never change it** after you released the script.

## 2. Minimal script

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

## 3. Top-level keys

| Key | Required | Meaning |
|---|---|---|
| `schema` | yes | `2` (version `1` files still load, but have no `info` / `icon` / `percent`) |
| `package_manager` | no | manager(s) the add-on works with: `"pacman"`, `"apt"`, `"dnf"`, `"any"`, or a list of up to three. Missing = `"pacman"`; see *Package managers* below |
| `id` | yes | unique id, see above |
| `title` | yes | name shown on the card and page |
| `description` | no | one or two sentences; also matched by search (including Arabic letter variants) |
| `version` | no | text, **or** a command object (see *Dynamic values*) |
| `author` | no | shown in “About this add-on package” |
| `keywords` | no | extra search words (any language: `"فلاشة"` works) |
| `show_on_home` | no | list it in the Home “Tools & Scripts” shelf |
| `category` | no | AppStream category id or title (`utilities`, `developer-tools`, `games`, …). Lists it in that **Categories** page too |
| `categories` | no | every category it belongs to, as a list: AppStream ids/titles and/or custom add-on category ids (`["artcraft", "graphics"]`). Merged with `category` |
| `repo` | no | the add-on repository it belongs to (`ahmed-x86`), see [ADDON_REPOS.md](ADDON_REPOS.md). One per add-on |
| `top_button` | no | a link button in the top-right corner of the run window, see *Top button* below |
| `info` | no | `download_mb`, `extracted_mb`, `installed_mb`, `note` (numbers, or command objects) |
| `icon` | no | one source or a list tried in order: `{"file": "x.svg"}`, `{"theme": "nvidia"}`, `{"url": "https://…png"}` |
| `vars` | no | initial variables (`{"gpu_model": "unknown"}`) |
| `start` | yes | name of the first step of the **install** flow |
| `uninstall` | no | name of the first step of the **uninstall** flow. Without it the Uninstall button never appears |
| `update` | no | name of the first step of the optional **update** flow. Without it, Update replays the install flow with the saved answers (see §6) |
| `steps` | yes | the state machine: `{ "step_name": { "type": …, … } }` |

**Unknown keys are errors.** A typo such as `on_succes` is rejected instead of silently changing behaviour. Every `goto` / `next` / `on_success` / `on_failure` must name an existing step.

### Top button

`top_button` puts one small link button in the top-right corner of the add-on's run window, so the user can open documentation while the script runs. It is shown on every screen of the install, update and uninstall flows.

```json
"top_button": {
  "label": "Arch Wiki - NVIDIA",
  "url": "https://wiki.archlinux.org/title/NVIDIA",
  "icon": "external-link",
  "position": "top-right"
}
```

- `label`: 1–40 characters, no control characters.
- `url`: `http://` or `https://` only, no white space. Clicking opens it in the default browser (`xdg-open`); any other scheme makes the file fail validation.
- `icon` and `position` are optional and, for now, accept only `"external-link"` and `"top-right"`.
- Without `top_button` the window is drawn exactly as before.

Stores older than 0.17.0 reject the unknown `top_button` key, like every other key added after their release.

### Package managers

A script declares which package manager(s) it can be used with. The store
compares it with the backend chosen at start-up by `tux-prime-package-manager`
(the `TUX_BACKEND` environment variable wins; otherwise the manager is detected
from the system). Only matching add-ons are listed in search, on Home and in
Categories, and only matching add-ons can be started or evaluated.

```json
"package_manager": "pacman"
```

```json
"package_manager": ["pacman", "apt", "dnf"]
```

Values:

| Value | Shown when the backend is |
|---|---|
| `"pacman"` | `pacman` or `libalpm` (the two Arch engines) |
| `"apt"` | `apt` |
| `"dnf"` | `dnf` |
| `"any"` | every recognised backend (`pacman`, `libalpm`, `apt`, `dnf`, `zypper`, `nix`) |

Rules:

- One string or a list of **1–3** managers; duplicates and more than three are
  rejected. `"any"` stands alone (it cannot be combined with a named manager).
- A file without `package_manager` means `"pacman"`, so scripts written before
  0.18.0 keep working on Arch.
- `zypper` and `nix` are recognised backends but have no add-ons shipped for
  them; a script can still opt into them by using `"any"`.
- With `TUX_BACKEND=zypper` or `TUX_BACKEND=nix` the package views are empty
  (no zypper/nix adapter yet), but the store no longer shows a dead window: it
  shows **only** the standalone add-on scripts whose `package_manager`
  matches — i.e. `"any"` (or `"zypper"` / `"nix"` respectively). Their pages,
  icons, screenshots, install, update and uninstall flows all work because they only
  need the JSON and its own folder.
- The engine also checks this field: a non-matching id cannot be started even
  if a stale page still holds it.

Stores older than 0.18.0 reject the unknown `package_manager` key, like every
other key added after their release.

### Home and Categories

`show_on_home` and the categories are independent:

- `show_on_home: true` adds the add-on to the Home **Add-on packages** shelf.
- `category: "utilities"` adds it to the **Categories → Utilities** page, even
  when `show_on_home` is `false`.
- `categories: ["artcraft", "graphics"]` adds it to **every** listed page at
  once. The singular `category` still works and is merged with the list, so
  both keys may be used in the same file.
- With none of them the add-on is still found by search and reachable through
  its own page.

```json
{
  "category": "graphics",
  "categories": ["artcraft"]
}
```

The example above lists the add-on in **Graphics & Photography** (AppStream) and
in **ArtCraft** (the custom category in `data/pacman/addon_categories/artcraft/`). The
order of the names is kept, repeated names are ignored, at most 16 are allowed.

`category` / `categories` accept:

- an AppStream category **id** or display **title** — case, spaces, `&`, `_`
  and `-` are ignored (`graphics`, `Graphics & Photography`, `raw:Graphics`);
- a **custom add-on category id or title** — the folder name below
  `data/pacman/addon_categories/` or its `title` (`artcraft`, `ArtCraft`).

Common AppStream ids:

| Id | Category |
|---|---|
| `audio-video` | Audio & Video |
| `developer-tools` | Developer Tools |
| `education` | Education |
| `games` | Games |
| `graphics` | Graphics & Photography |
| `office` | Office |
| `science` | Science |
| `communication` | Communication & News |
| `utilities` | Utilities |

An unknown name is logged as a warning and skipped; the add-on still appears in
the other categories it named, in Home and in search. An AppStream category
must exist on the user's machine (for example it is missing when AppStream
itself is missing), while a custom add-on category ships with the store. A
custom category wins when it has the same id or title as an AppStream one.

The Categories page shows the add-on like any package, with its real title,
description, version and installed state; clicking it opens the add-on page.
See [TAXONOMY.md](TAXONOMY.md#add-on-packages-in-categories) and
[TAXONOMY.md](TAXONOMY.md#custom-add-on-categories).

Stores older than 0.15.0 reject the unknown `category` / `categories` keys, like
every other key added after their release.

## 4. Variables

- Declared in `vars`, set by `choice`, `text_input` and `path_picker` (`store_as`), `check` (`capture`), `set`, `record` and button `set`.
- Names: start with a lowercase letter, then lowercase letters, digits, `_` (max 48 chars).
- In JSON **text** (titles, messages, `argv` items, conditions) write `${name}`. An unknown variable is empty. `$$` is a literal `$`.
- In **shell text** `${name}` is deliberately **not** replaced. The value arrives as the environment variable `TUX_VAR_NAME` (upper-case). Always quote it: `"$TUX_VAR_NAME"`. This way a value can never change the structure of a command.
- Variables bigger than 8 KiB are not exported to commands.
- The engine fills some for you: `script_id`, and after a failed command `last_failed` (its label), `last_exit_code`, `last_output` (last 2000 chars).

### Conditions (`when`)

All parts present must hold (AND). Unset variables compare as `""`. Operands are interpolated.

```json
{ "var": "driver", "eq": "open" }
{ "var": "driver", "ne": "${gpu_branch}" }
{ "var": "gpu_branch", "one_of": ["470xx", "390xx"] }
{ "all": [ {…}, {…} ] }   { "any": [ {…}, {…} ] }   { "not": {…} }
```

## 5. Step types

Every step has `"type"`. Text fields accept a string **or an array of lines** (joined with `\n`), which is how you write long messages and multi-line shell code in JSON.

### `dialog` — message with buttons
```json
{ "type": "dialog", "title": "…", "message": ["line 1", "line 2"], "tone": "info",
  "buttons": [ { "label": "Continue", "style": "primary", "goto": "next_step" },
               { "label": "Cancel", "exit": true } ] }
```
`tone`: `info` (default) · `warning` · `error` · `success`. `style`: `primary` · `secondary` (default) · `danger`. A button needs **exactly one** of `goto` or `exit` (ends the script). It may also carry `"set": {"var": "value"}`.

### `choice` — pick one option
```json
{ "type": "choice", "title": "Pick", "store_as": "flavour", "default": "${suggested}", "next": "confirm",
  "continue_label": "Continue",
  "options": [ { "value": "a", "label": "Option A", "hint": "Explains A.",
                 "notes": [ { "when": {"var": "suggested", "eq": "a"}, "text": "✔ Recommended" } ],
                 "visible_if": { "var": "advanced", "eq": "yes" },
                 "set": { "pkgs": "foo bar" }, "goto": "special_step" } ],
  "buttons": [ { "label": "Back", "goto": "welcome" } ] }
```
The chosen `value` goes into `store_as`. An option's `set` is applied when picked; its `goto` overrides `next`. Values must be unique and non-empty.

Two more input steps follow the same shape (`title`, `message`, `tone`, `store_as`, `next`, `continue_label`, extra `buttons`). **Neither is mandatory**: keep using plain `choice` everywhere, or mix text boxes and path pickers in wherever they make sense. Existing scripts keep working unchanged; a store older than the release that adds them rejects a script that uses them (unknown step type), like every other key added after its release.

**Required by default; `"skippable": true` per field.** Every input field (`choice`, `text_input`, `path_picker`) is required unless its own step says `"skippable": true`: the user must give a valid answer before continuing (for a `multiple` choice, `min_select` still applies). A skippable field shows a **Skip** button beside Continue; pressing it — or, on a text/path field, leaving the box empty and pressing Continue — moves on with `store_as` empty and a tell-tale marker variable set: `<store_as>_skipped` is `"true"` after a skip and `"false"` after a real answer (set only for skippable fields), so later steps branch on it:

```json
{ "type": "branch", "cases": [ { "when": { "var": "nickname_skipped", "eq": "true" }, "goto": "no_nickname" } ], "default": "has_nickname" }
```

Skipping only waives the *requirement to answer*: a skippable field the user does fill in goes through full validation exactly as a required one (rules, extension filter, `validate` command). When the key is omitted the field is required, so existing scripts are unaffected.

### `text_input` — type free text
```json
{ "type": "text_input", "title": "Code name", "store_as": "code_name",
  "placeholder": "hey-you@tux-3!", "required": true,
  "forbidden_characters": "/\"' ", "required_characters": "@",
  "required_substring": "tux", "starts_with": "hey-", "ends_with": "!",
  "error_starts_with": "The code name must start with “hey-”.",
  "next": "confirm", "continue_label": "Continue" }
```
The user types into a text box (`placeholder` is the grey hint, `default` prefills the box, interpolated like a choice `default`). The typed text — exactly as typed — goes into `store_as`.

Every rule is **optional**, and they combine freely (use none and any text is accepted):

- `required` (default `false`): refuse an empty answer. Without it, an empty answer is accepted and **no other rule runs on it**.
- `forbidden_characters`: a string whose characters must **not** appear anywhere in the text (for example `"/\"' "` forbids slashes, quotes and spaces).
- `required_characters`: a string whose characters must **every one** appear somewhere in the text.
- `required_substring`: text that must appear somewhere — one string, or a list in which **every** entry must appear.
- `starts_with` / `ends_with`: the text must begin / end with that string.
- `exact_match`: a list (one value, two, or any number up to 64; unique and non-empty) — the typed text must match **exactly one** entry, character for character. This turns free typing into "type one of these N exact strings, with no modification".

Rules are checked in this order and the first failure is shown under the box: required → exact_match → forbidden_characters → required_characters → required_substring → starts_with → ends_with. Each failure has a built-in message naming the problem; override any of them with `error_required`, `error_forbidden_characters`, `error_required_characters`, `error_required_substring`, `error_starts_with`, `error_ends_with` or `error_exact_match`.

While the user types, the window already checks the rules (Continue stays disabled and the refusal is shown as soon as the text is wrong); the engine checks again on Continue — it is the authority — and, on a refusal, shows the same screen again with the typed text kept, so the user only corrects the mistake. An optional `validate` command (below) runs after these rules pass.

**The current text is what counts — always.** Validation is re-run on *every* change (each keystroke, paste, or dialog pick), never just once when a value was first picked or typed: edit a valid answer into an invalid one and Continue disables at once, with the error updated live under the box; edit it back to valid and it enables again. This includes the `validate` command: the window asks the engine to judge the new text (and shows its refusal inline), and Continue stays disabled while the verdict is pending or negative — a previously accepted value confers nothing after an edit. Only a field declared `"skippable": true` may be continued past empty (see the note above `text_input`).

### `path_picker` — type or browse for a path
```json
{ "type": "path_picker", "title": "Installer file", "store_as": "app_file",
  "target": "file", "extensions": [".AppImage", ".deb", ".rpm"],
  "placeholder": "/path/to/app.AppImage", "next": "confirm" }
```
The screen shows a text box — type or paste a path (`~/…` is understood) — **and a small folder icon beside it** that opens the desktop's file dialog (`zenity --file-selection`, or `kdialog` when zenity is missing) to browse instead. The picked or typed path (surrounding white space trimmed) goes into `store_as`, like an answered `choice`. `default` prefills the box and is also where the dialog opens (the folder itself, or a file's parent folder).

- `target`: `"folder"` (default) or `"file"` — what the dialog asks for, and what the path is checked against: a path that exists but is a file where a folder was asked (or the reverse) is refused.
- `required` (default **`true`** for a path picker): refuse an empty answer.
- `must_exist` (default **`true`**): refuse a path that does not exist — so a picked path edited into a nonexistent one (a mistyped name, say) blocks Continue at once, with “This path does not exist.” shown under the box. Set `"must_exist": false` only when the path may legitimately not exist yet (for example a folder the script will create); even then, a path that *does* exist is still checked against `target`.

For `target: "file"` the name filter is a **suffix** match, case-insensitive (so `".tar.gz"` works as one suffix):

| Form | Meaning |
|---|---|
| `"extensions": "*"` (or `".*"`, or omitted) | any file extension |
| `"extensions": ".jpg"` | only that suffix (`"jpg"` and `"*.jpg"` are read as `".jpg"`) |
| `"extensions": [".AppImage", ".deb", ".rpm"]` | any one of the listed suffixes |
| `"exclude_extensions": [".jpg", ".png"]` | any extension **except** these |

Precedence, so the intent is never ambiguous: an *exclude* list only makes sense with `"*"`/omitted extensions, and combining it with a restrictive allow list is a validation error (the allow list already says what is accepted); `"*"` inside `exclude_extensions` is likewise rejected (it would forbid everything), and `extensions` on a folder step is an error. The native dialog receives the allow list as its filter when one exists; an exclude list cannot be expressed natively, so the dialog opens unfiltered and a picked excluded file is refused with an error the user can correct by re-picking. Custom refusal texts: `error_required`, `error_extension`, `error_exclude_extension`, `error_not_folder`, `error_not_file`, `error_not_exist`.

### Validation scripts (`validate`) — for `text_input` and `path_picker`
Both steps accept an optional `validate` command, for checks the built-in rules cannot express (needs a digit, is a real URL, the folder is writable…). It is an ordinary command object — `shell`, `argv`, or `script` + `args` from the add-on's own folder — run silently and **never as root** (the usual check timeouts apply), exactly like a `check` step's command:

```json
"validate": { "label": "Checking the code name", "script": "check-code-name.sh", "args": ["${code_name}"] }
```

- The candidate value is available as `$TUX_VAR_<STORE_AS>` (upper-case, e.g. `$TUX_VAR_CODE_NAME`), `$TUX_VAR_VALUE` and `$TUX_VAR_INPUT_VALUE`, and in `args` as `${store_as}` — as data, never pasted into a shell line.
- **It runs live, on the current text.** Whenever the box changes and the declarative rules pass, the engine runs the command on the new value (rapid typing is drained to the latest text, so a slow typist costs one run, not one per keystroke) and shows the verdict inline. **Continue stays disabled until this exact text has been accepted**: editing a picked path into one the script rejects (wrong extension, a path that does not exist, refused here) blocks continuing exactly like typing a fresh invalid value — the engine also re-checks on Continue itself, so no race can slip a stale value through. Keep validation scripts fast: while one runs, Continue waits.
- **Exit code 0 accepts** the value; any other exit (or a timeout) refuses it: the same screen is shown again with the text kept and an error under the box, and the script does not go on until an accepted value is entered (or a `Back`, `Skip`, or exit button is pressed).
- The error shown is `error_validate` when the step sets one, else the **first line of the command's output** (so a script can print its own refusal reason), else a built-in message.

`data/scripts/hello-test-id-2.json` demonstrates all of this end to end (code name with every text rule + `check-code-name.sh`, an exact_match word, a folder picker, and the `"*"`, single, list and exclude file pickers).

### `check` — silent command
```json
{ "type": "check", "command": { "label": "Looking for yay…", "shell": "command -v yay >/dev/null 2>&1" },
  "capture": "result", "on_success": "ok_step", "on_failure": "fail_step" }
```
Exit code 0 = success. Runs **silently, never as root**, default timeout 20 s. `capture` stores the trimmed standard output in a variable **even when it fails**. Idiom used by the shipped scripts: print an error text and `exit 0`, then `branch` on `capture != ""`.

### `run` — visible commands with a progress bar
```json
{ "type": "run", "title": "Installing…", "message": "Please wait.",
  "commands": [ { "label": "Installing build tools", "shell": ["pacman -S --needed --noconfirm base-devel"],
                  "root": true, "weight": 2, "expected_secs": 40, "percent": 30 } ],
  "on_success": "next_step", "on_failure": "install_failed", "echo": false }
```
- A command has **exactly one** of `shell` (run with `sh -c`) or `argv` (program + arguments, no shell, `${var}` allowed).
- `root: true` runs it through **pkexec** (polkit shows the password dialog). Only `run` commands may be root.
- `when` skips a command; `ignore_failure` keeps going after a failure; `timeout_secs` kills it; `env` adds environment variables.
- Progress: `weight` (relative share), `expected_secs` (shapes the bar), `percent` (absolute 0–100 once this command is done — also works across several `run` steps).
- Without `on_failure` a generic error screen is shown. `echo: true` also prints the output to the terminal the store was started from (handy while developing).

### `branch` — decide
```json
{ "type": "branch", "cases": [ { "when": {"var": "err", "ne": ""}, "goto": "failed" } ], "default": "continue" }
```
First matching case wins.

### `set` — assign variables
`{ "type": "set", "vars": { "msg": "text ${other}" }, "next": "step" }`

### `print` — write to the terminal the store was started from
`{ "type": "print", "text": "debug ${var}", "next": "step" }`

### `record` — remember what the install did (the **install record**, see §7)
```json
{ "type": "record", "set": { "installed_driver": "${driver}" },
  "packages": ["${driver_packages}"], "files": ["~/.local/share/ventoy", "/opt/thing"], "next": "done" }
```

### `finish` — end the flow
```json
{ "type": "finish", "title": "Installation Complete", "message": "…", "success": true, "button": "Close", "mark": "installed" }
```
`mark` tells the store what this ending means: `"installed"` writes the finished record, `"uninstalled"` deletes it. Without `mark` the record is left as it is.

## 6. Install, update and uninstall

### Install flow
1. The user opens the add-on page and presses **Install**. The engine starts at `start`.
2. A script from the user's folder first shows a **trust screen** with every command that asks for administrator rights; nothing runs until the user agrees.
3. Typical shape: `dialog` (explain) → `check` (tools / network / free space) → `choice` (options) → `dialog` (confirm) → `run` (do it) → `check` (verify) → `record` → `finish` with `"mark": "installed"`.
4. Put the **`record` step after the commands succeeded**, right before `finish`. Then the record never claims something that was not done.

### Uninstall flow
1. The page shows **Uninstall** only when the script has `uninstall` **and** an install record exists.
2. The engine starts at the `uninstall` step. It sees the record as variables:
   - every variable chosen during the install (`driver`, …) and every `record.set` value,
   - `${installed_version}`,
   - `${recorded_packages}` — recorded pacman packages joined with spaces (use `$TUX_VAR_RECORDED_PACKAGES` in shell),
   - `${recorded_files}` — recorded files, one per line (`$TUX_VAR_RECORDED_FILES`).
3. Typical shape: `dialog` (what will be removed, `danger` button) → optional `check` (pacman locked? pkexec present?) → `run` (remove) → `finish` with `"mark": "uninstalled"`.
4. Reaching a `finish` with `"mark": "uninstalled"` deletes the record. If the removal fails, **do not mark** — the record stays so the user can try again.

Safe removal snippets (the shipped scripts use exactly these):

```sh
# files: only inside $HOME
printf '%s\n' "$TUX_VAR_RECORDED_FILES" | while IFS= read -r f; do
  case "$f" in "$HOME"/*) rm -rf -- "$f"; echo "removed $f" ;; *) echo "skipped $f" ;; esac
done

# packages: only those still installed (run with "root": true)
inst=""; for p in $TUX_VAR_RECORDED_PACKAGES; do pacman -Qq "$p" >/dev/null 2>&1 && inst="$inst $p"; done
[ -n "$inst" ] && pacman -Rns --noconfirm $inst
```

### Update flow

An installed add-on shows **Update** instead of **Run again** when the store knows a newer version than the one in its install record:

- The page compares the record's `installed_version` with the script's `version`.
- `version` may be written in the JSON or printed by its command. A script from the user's folder with a dynamic version shows **Run again** until the user presses **Calculate size and version** — the comparison needs a value.
- Only a **strictly newer** version shows Update. Equal, older and unknown versions keep **Run again**. Numeric parts are compared as numbers (`1.10` is newer than `1.9`), letter parts case-insensitively, separators and a leading `v` are ignored, and `1.2.0-1` counts as newer than `1.2.0`.
- Pressing Update runs the update flow, ending with a `finish` that has `"mark": "installed"` so the record is completed and the new version is stored.

There are two update strategies:

**1. No `update` key: replay the install flow.** The engine starts at `start` and runs the normal install steps, but it does not ask anything again:

- `choice`, `text_input` and `path_picker` take their answer from the install record (`vars` saved by `record` / `mark: installed`); a saved option that no longer exists falls back to `default`, then to the first remaining option;
- `dialog` continues with its primary button, or with the first button that goes to a step when there is no primary one;
- `check`, `run`, `record`, `branch`, `set`, … run normally, so the commands perform the update.

This needs no extra JSON. Make the install commands safe to run again (for example `pacman -S --needed`, or detect what is already installed first).

**2. With `update`: your own steps.** Add a top-level `update` key naming the first step. It works like `uninstall`: the engine starts there and runs the update steps, asking normally.

```json
{
  "schema": 2,
  "id": "my-tool-id-1",
  "title": "My Tool",
  "version": "2.0",
  "start": "install_start",
  "update": "update_start",
  "uninstall": "un_start",
  "steps": {
    "install_start": { "type": "finish", "title": "Installed", "mark": "installed" },
    "un_start": { "type": "finish", "title": "Removed", "mark": "uninstalled" },
    "update_start": {
      "type": "run",
      "title": "Updating My Tool…",
      "commands": [
        { "label": "Updating", "shell": "pacman -S --noconfirm my-tool", "root": true }
      ],
      "on_success": "update_done",
      "on_failure": "update_failed"
    },
    "update_done": { "type": "finish", "title": "Updated", "message": "My Tool is up to date.", "mark": "installed" },
    "update_failed": { "type": "finish", "title": "Update failed", "success": false }
  }
}
```

- The update flow sees every saved choice and `record.set` value, plus `${previous_version}` (the `installed_version` from the record). If a `check` captures `installed_version`, that new value is written to the record; otherwise the script's written `version` (or the version the page showed) is used.
- End with `"mark": "installed"` so the record is completed and the version is refreshed. Without it (and without a `record` step) the page keeps offering Update.
- A custom flow may ask questions and use any step type; it is not auto-answered.
- `update` must name an existing step. Stores older than the release that adds script updates reject the unknown key, like every other key added after their release.

`hello-test-id-2` is a working example: its `version` is today's date from `today-s-version.sh`, the install flow captures it into `installed_version`, and its `update` flow rewrites the hello files. Install it once, then open its page after the date changes (or set the receipt's `installed_version` to an older date) to see **Update**.

## 7. Install records ("fingerprints" / receipts)

A record is a small JSON file written by the engine: `~/.local/share/tux-store/addons/<id>.json` (`$XDG_DATA_HOME` respected). It is what makes the page say **Installed** and what the update and uninstall flows read.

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

| Field | Written by | Meaning |
|---|---|---|
| `complete` | `finish` + `mark: installed` | `false` while an install is only partly done (a `record` step ran but the flow did not finish) |
| `installed_at` | `mark: installed` | Unix seconds |
| `installed_version` | `record` / `mark: installed` | the version that was installed. `record` writes it as soon as it is known; `mark: installed` refreshes it. The value is the variable `installed_version` when non-empty (capture it with a `check`), else the script's written `version`, else the newer version the page showed when Update was pressed; an empty value never erases a known one |
| `vars` | `record` / `mark: installed` | snapshot of the user's choices (engine variables `last_*`, `recorded_*`, `script_id`, `installed_version` and `previous_version` are left out) |
| `values` | `record.set` | values you asked to remember |
| `packages` | `record.packages` | pacman packages; each word must be a valid package name; duplicates are ignored |
| `files` | `record.files` | absolute paths or `~/…`; `..` and `/` are rejected; the install **stops with an error** on a bad path |

Notes:

- You may use several `record` steps (e.g. after each phase); they accumulate.
- `installed_version` is the version shown beside the installed date and the one the **Update** button compares with the script's `version`. A record without an installed version (for example one written by an older store) still loads: its version is empty, so the page shows **Run again** until the add-on is installed once more.
- The file is written atomically, so a crash never leaves half a record.
- Deleting the JSON by hand makes the store forget the install (the page shows **Install** again).
- Ids are validated, so a record can never be written outside its folder.

## 8. Dynamic values (`version`, `info`)

`version` and the three `info` sizes can be a plain value **or** a command that prints it:

```json
"version": { "label": "Latest version", "shell": ["pacman -Si nvidia-utils | awk '/^Version/ {print $3; exit}'"] },
"info": { "download_mb": { "label": "Download size", "shell": "echo 15" }, "installed_mb": 50, "extracted_mb": 50,
          "note": "Shown under the sizes." }
```

The command runs silently, without root, with a time limit; the **last non-empty line** of its output is used (for sizes: the first number on that line, rounded up, in MB). Scripts from the user's folder only run these after the user presses the “Calculate” button.

## 9. Checking a script: `--check-script`

```bash
tux-store --check-script ~/.config/tux-store/scripts/my-tool-id-1.json
```

Uses the store's own loader, so *valid* here means the store will load it. On a problem it prints the reason and a hint (misspelled key, missing key, unknown step type, broken JSON) and exits with code 1. When the file is valid it also lists warnings: steps nothing leads to; no `finish` with `"mark": "installed"` / `"uninstalled"`; no `uninstall`; an update flow that never reaches `"mark": "installed"`; uninstall without any `record` step in the install flow; missing description / keywords; an icon file that is not next to the JSON; and the list of commands that ask for administrator rights.

## 10. Checklist before you ship a script

1. `uninstall` points to a step and the flow ends in `"mark": "uninstalled"`.
2. Everything the install creates is listed in a `record` step (`files` / `packages`).
3. If you define `update`, it ends in `"mark": "installed"`; if you do not, the install commands are safe to run again (Update replays them with the saved answers).
4. Every `root` command is justified; checks never use `root`.
5. Shell variables are used as `"$TUX_VAR_X"` (quoted), never pasted into the command.
6. Every failure path ends in a `dialog` with `"tone": "error"` and a `Close` button.
7. Run it: `TUX_LOG=debug ./target/debug/tux-store`, open the page, install, update, uninstall, check `~/.local/share/tux-store/addons/`.
8. If it should appear in Categories, add a valid `category` or `categories` and check that page; it appears there even when `show_on_home` is `false`.
9. The shipped files are good templates: `multimedia-codecs-id-1.json` (a choice, "only what is missing" detection, record of just the new packages, safe per-package uninstall), `hello-test-id-2.json` (all step types, plus a date-based version and the custom update flow), `ventoy-installer-id-1.json` (Ventoy: download + extract + shortcut + file-based uninstall), `nvidia-drivers-id-1.json` (checks, choices, root, package-based uninstall), `crabdisk-id-1.json` / `nazra-id-1.json` (download the package of a GitHub release, read its metadata, install it, record and remove it; `-apt-` and `-dnf-` variants show the same flow for `.deb` and `.rpm`; all of them belong to the `ahmed-x86` add-on repository).

## Screenshots (0.10.0)

Optional top-level key, shown as the Screenshots slider on the script's page:

```json
"screenshots": [ { "file": "my-script-id-1.png" }, { "url": "https://raw.githubusercontent.com/me/repo/main/2.png" } ]
```

Each item has exactly one of `file` (bare `.png`/`.jpg`/`.jpeg` name next to the JSON) or `url` (`https://` on a trusted host). Max 12, order kept. Details: `SCREENSHOTS.md`. Stores older than 0.10.0 reject the key, as with every unknown key.

## Check boxes, option pictures, real progress, logs (0.11)

**Check boxes.** `choice` with `"multiple": true` shows check boxes. `store_as` receives every ticked `value` joined with spaces, in option order (`for x in $TUX_VAR_EXTRAS; do …; done`). `default` is a space-separated list of values ticked at the start; `min_select` (default 0) is how many must be ticked to continue. Values must not contain white space and options cannot have `goto` in a multiple choice. Each ticked option's `set` is applied. The radio-button choice is unchanged.

**Option pictures.** Any option (radio or check box) may have `"icon"`, with the same sources as the add-on icon: `{"file": "x.svg"}` (next to the JSON), `{"theme": "firefox"}`, `{"url": "https://…png"}`, or a list tried in order.

**Progress bar.** `percent` is cumulative over the whole add-on (e.g. 50, then 90, then 100); the label of the running command is shown beside the bar. Inside a command the bar can follow real progress instead of creeping:
- `"progress": "percent"` reads the last `NN%` from the command's output (`curl -#`, `wget`, `rsync --info=progress2`);
- any command can print `TUX_PROGRESS=NN` (0–100); that line is hidden.
The bar then moves from the previous `percent` to this command's `percent` and ends exactly there.

**Logs.** Every install/update/uninstall that runs a command or fails saves what the console showed (colours removed, progress meters collapsed) to `~/.local/state/tux-store/logs/tux-store-<HH-MM-SS>-<YYYY-MM-DD>-<add-on title>.log` (`$XDG_STATE_HOME` respected). The path is shown on the last screen and in the console.

## Script files in a folder (instead of bash inside JSON)

Put a folder named like the JSON **without `.json`** beside it:

```
data/scripts/nvidia-drivers-id-1.json
data/scripts/nvidia-drivers-id-1/nvidia-install.sh
data/scripts/nvidia-drivers-id-1/detect.py
```

A command then names only the file:

```json
{ "label": "Installing the driver", "script": "nvidia-install.sh", "root": true,
  "args": ["--branch", "${driver}", "@{extras}"], "progress": "percent", "percent": 80 }
```

- The store finds the folder itself; `script` is a bare file name (no `/`). Works in `run` and `check` steps and in `version`/`info` commands.
- The file must start with `#!` (`#!/bin/bash`, `#!/usr/bin/env python3`, …). It need not be executable.
- `args`: `"${var}"` is one argument; an element that is exactly `"@{var}"` becomes one argument per space-separated word, which is what a `multiple` choice stores. Variables are also in the environment as `$TUX_VAR_<NAME>`, and `$TUX_ADDON_DIR` is the folder (to call sibling files).
- `root`, `when`, `ignore_failure`, `timeout_secs`, `percent`, `progress`, `TUX_PROGRESS=NN` and the log all work exactly as for `shell`/`argv`. A symlink cannot lead outside the folder.
- `tux-store --check-script` warns about a missing file or a missing `#!` line. User add-ons: put the folder in `~/.config/tux-store/scripts/` beside the JSON.

> **All shipped add-ons use this layout.** Each `data/scripts/<name>.json` has a folder `data/scripts/<name>/` with its `.sh` files; the JSON only lists steps, choices and file names. The folder is named after the JSON file (not the `id`).
>
> **Asking a script for information.** A silent `check` step can call a script with parameters and show the result to the user before anything is installed:
> `{"type":"check","command":{"script":"query.sh","args":["latest","${tool}"]},"capture":"latest","on_success":"confirm","on_failure":"error"}` — then use `${latest}` in the next dialog (`"Latest Laravel: ${latest}"`). Checks never run as root and are limited to 20 s by default (`timeout_secs`).
