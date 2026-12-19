//! The **script** ("interactive add-on") definition format.
//!
//! A script is one JSON file describing a small state machine of *steps*:
//! dialogs, choice lists, silent checks, visible command runs, branches…
//! Both the search module (to list scripts in the store) and the script
//! engine (to execute them) load files through this module, so a file is
//! validated exactly once, in exactly one way.
//!
//! Safety rules enforced here (see `DOCS/SCRIPTS_SYSTEM.md`):
//! * unknown JSON keys are errors (a typo such as `on_succes` must never
//!   silently change what a script does);
//! * every `goto` must point to an existing step;
//! * a command is either an `argv` array (never passed through a shell) or an
//!   explicit `shell` text;
//! * `check` steps run silently and therefore can never use `root`.

use crate::backend::BackendKind;
use crate::text::is_valid_package_name;
use crate::Package;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Newest format version. Version 1 files (no `info`, no `percent`) still load.
pub const SCHEMA: u32 = 2;
pub const MIN_SCHEMA: u32 = 1;
pub const MAX_STEPS: usize = 200;
pub const MAX_COMMANDS: usize = 64;
pub const MAX_OPTIONS: usize = 40;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_TEXT: usize = 40_000;
pub const MAX_TOP_BUTTON_LABEL: usize = 40;
const MAX_URL_LEN: usize = 2048;

// ───────────────────────────── small value types ─────────────────────────────

/// A string, or an array of lines joined with `\n` (handy for long messages
/// and shell snippets, because JSON has no multi-line strings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    One(String),
    Lines(Vec<String>),
}

impl Default for Text {
    fn default() -> Self {
        Text::One(String::new())
    }
}

impl Text {
    pub fn joined(&self) -> String {
        match self {
            Text::One(s) => s.clone(),
            Text::Lines(l) => l.join("\n"),
        }
    }

    fn len(&self) -> usize {
        match self {
            Text::One(s) => s.len(),
            Text::Lines(l) => l.iter().map(|x| x.len() + 1).sum(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Info,
    Warning,
    Error,
    Success,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonStyle {
    Primary,
    #[default]
    Secondary,
    Danger,
}

/// A condition over variables. All present parts must hold (logical AND).
/// Unset variables compare as the empty string. Operands are interpolated, so
/// `{"var": "driver", "ne": "${gpu_branch}"}` compares two variables.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cond {
    #[serde(default)]
    pub var: Option<String>,
    #[serde(default)]
    pub eq: Option<String>,
    #[serde(default)]
    pub ne: Option<String>,
    #[serde(default)]
    pub one_of: Option<Vec<String>>,
    #[serde(default)]
    pub all: Option<Vec<Cond>>,
    #[serde(default)]
    pub any: Option<Vec<Cond>>,
    #[serde(default)]
    pub not: Option<Box<Cond>>,
}

// Shared with every other metadata file that declares a backend.
pub use crate::package_manager::{PackageManager, PackageManagers};

pub type Vars = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub label: String,
    #[serde(default)]
    pub style: ButtonStyle,
    /// Go to this step…
    #[serde(default)]
    pub goto: Option<String>,
    /// …or end the script (exactly one of `goto` / `exit`).
    #[serde(default)]
    pub exit: bool,
    /// Variables to set when pressed.
    #[serde(default)]
    pub set: Vars,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub text: String,
    #[serde(default)]
    pub when: Option<Cond>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    pub label: String,
    #[serde(default)]
    pub hint: Text,
    /// Extra lines under the hint, each optionally conditional.
    #[serde(default)]
    pub notes: Vec<Note>,
    /// Only shown when this holds.
    #[serde(default)]
    pub visible_if: Option<Cond>,
    /// Variables set when this option is picked (besides `store_as`).
    #[serde(default)]
    pub set: Vars,
    /// Overrides the step's `next` for this option (not allowed in a
    /// `multiple` choice, where several options are picked at once).
    #[serde(default)]
    pub goto: Option<String>,
    /// A small picture shown beside the option. Same sources as the add-on's
    /// own `icon`: `{"file": "x.svg"}`, `{"theme": "firefox"}`, `{"url": "https://…png"}`,
    /// or a list of them tried in order.
    #[serde(default)]
    pub icon: Option<IconSpec>,
}

/// One string, or a list of strings. Used where a script author may give a
/// single value (`"required_substring": "@tux"`, `"extensions": ".jpg"`) or
/// several (`"required_substring": ["@tux", "!"]`, `"extensions": [".deb", ".rpm"]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StringOrList {
    One(String),
    Many(Vec<String>),
}

impl StringOrList {
    pub fn into_vec(self) -> Vec<String> {
        match self {
            StringOrList::One(s) => vec![s],
            StringOrList::Many(v) => v,
        }
    }

    pub fn as_vec(&self) -> Vec<String> {
        match self {
            StringOrList::One(s) => vec![s.clone()],
            StringOrList::Many(v) => v.clone(),
        }
    }
}

/// Which kind of free-form answer a step collects: typed text, or a path
/// picked with the file dialog / typed into the box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    #[default]
    Text,
    Path,
}

/// Whether a `path_picker` step asks for a folder or for a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathTarget {
    #[default]
    Folder,
    File,
}

/// Normalise one extensionfilter entry to `"*"` (any) or a lower-case suffix
/// starting with `.` (`.jpg`). Accepts `"*"`, `".*"`, `"*.jpg"`, `".jpg"` and
/// `"jpg"`. Returns `None` for anything else (empty, white space, a path…).
pub fn normalize_extension(ext: &str) -> Option<String> {
    let e = ext.trim().to_ascii_lowercase();
    if e == "*" || e == ".*" {
        return Some("*".into());
    }
    let body = e.strip_prefix("*.").or_else(|| e.strip_prefix('.')).unwrap_or(&e);
    if body.is_empty()
        || body.len() > 32
        || !body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'))
        || body.starts_with('.')
        || body.ends_with('.')
    {
        return None;
    }
    Some(format!(".{body}"))
}

/// The declarative rules of a `text_input` / `path_picker` step, in one place:
/// the script engine carries these to the UI (in
/// [`crate::ScriptInputView`]) so both validate with the very same code
/// ([`InputRules::validate`]). The optional `validate` *command* is not part
/// of this — only the engine runs it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRules {
    #[serde(default)]
    pub kind: InputKind,
    /// An empty answer is refused. Checked first; when it is not required an
    /// empty answer is accepted and no other rule runs.
    #[serde(default)]
    pub required: bool,
    /// The field may be left empty (the UI shows a "Skip" button): an empty
    /// answer is then accepted — and recorded as skipped, see
    /// [`skipped_var_name`] — even when `required` is set. A *filled* answer
    /// still goes through every rule below. Default `false` (the field is
    /// required, exactly as scripts written before this key behaved).
    #[serde(default)]
    pub skippable: bool,
    // ── text_input rules ──
    #[serde(default)]
    pub forbidden_characters: String,
    #[serde(default)]
    pub required_characters: String,
    #[serde(default)]
    pub required_substrings: Vec<String>,
    #[serde(default)]
    pub starts_with: Option<String>,
    #[serde(default)]
    pub ends_with: Option<String>,
    /// The answer must be exactly one of these strings (case-sensitive).
    #[serde(default)]
    pub exact_match: Vec<String>,
    // ── path_picker rules ──
    /// Folders: only meaningful for kind `path`.
    #[serde(default)]
    pub target_folder: bool,
    /// Normalised allow list (`"*"` = any). Empty = any extension.
    #[serde(default)]
    pub allow_extensions: Vec<String>,
    /// Normalised deny list. Only used when the allow list is `"*"`/empty.
    #[serde(default)]
    pub exclude_extensions: Vec<String>,
    #[serde(default)]
    pub must_exist: bool,
    // ── custom error messages (empty = the built-in default) ──
    #[serde(default)]
    pub error_required: String,
    #[serde(default)]
    pub error_forbidden_characters: String,
    #[serde(default)]
    pub error_required_characters: String,
    #[serde(default)]
    pub error_required_substring: String,
    #[serde(default)]
    pub error_starts_with: String,
    #[serde(default)]
    pub error_ends_with: String,
    #[serde(default)]
    pub error_exact_match: String,
    #[serde(default)]
    pub error_extension: String,
    #[serde(default)]
    pub error_exclude_extension: String,
    #[serde(default)]
    pub error_not_folder: String,
    #[serde(default)]
    pub error_not_file: String,
    #[serde(default)]
    pub error_not_exist: String,
}

/// The variable that records *whether a skippable field was skipped*:
/// `<store_as>_skipped` is `"true"` after a skip and `"false"` after a real
/// answer (only ever set for fields declared `"skippable": true`). Later
/// steps branch on it, e.g. `{"var": "nickname_skipped", "eq": "true"}`.
pub fn skipped_var_name(store_as: &str) -> String {
    format!("{store_as}_skipped")
}

fn pick(custom: &str, fallback: String) -> String {
    if custom.is_empty() {
        fallback
    } else {
        custom.to_string()
    }
}

/// Expand a leading `~/` (the stored value itself is kept exactly as typed).
fn expand_home(v: &str) -> PathBuf {
    if let Some(rest) = v.strip_prefix("~/") {
        crate::paths::home().join(rest)
    } else if v == "~" {
        crate::paths::home()
    } else {
        PathBuf::from(v)
    }
}

impl InputRules {
    /// Is this answer the empty one? (A path is trimmed first; text is taken
    /// exactly as typed, so spaces are content there.)
    pub fn is_blank(&self, value: &str) -> bool {
        if self.kind == InputKind::Path {
            value.trim().is_empty()
        } else {
            value.is_empty()
        }
    }

    /// Does this (possibly empty) answer satisfy the field — the rules, or,
    /// for a `skippable` field, simply being left empty? This is the check
    /// the UI applies to the *current* text on every edit, and the engine
    /// re-applies it on Continue. (The optional `validate` command is not
    /// part of this; only the engine runs it.)
    pub fn accepts(&self, value: &str) -> bool {
        (self.skippable && self.is_blank(value)) || self.validate(value).is_ok()
    }

    /// Validate one answer against these rules. `Err` is a ready-to-show
    /// message: the author's own `error_…` text when given, else a built-in
    /// one naming the problem. Rules run in a fixed order — required,
    /// exact_match, forbidden, required characters, required substrings,
    /// starts/ends with (text); required, exists, folder/file, extension,
    /// excluded extension (path) — so the first failure is the one shown.
    /// A `path` answer is trimmed of surrounding white space first; a `text`
    /// answer is taken exactly as typed.
    pub fn validate(&self, value: &str) -> Result<(), String> {
        let v = if self.kind == InputKind::Path { value.trim() } else { value };
        if v.is_empty() {
            if self.required {
                return Err(pick(&self.error_required, "Please enter a value.".into()));
            }
            return Ok(());
        }
        match self.kind {
            InputKind::Text => {
                if !self.exact_match.is_empty() && !self.exact_match.iter().any(|x| x == v) {
                    return Err(pick(
                        &self.error_exact_match,
                        format!("Type exactly one of: {}", self.exact_match.join(", ")),
                    ));
                }
                if let Some(c) = v.chars().find(|c| self.forbidden_characters.contains(*c)) {
                    return Err(pick(
                        &self.error_forbidden_characters,
                        format!("The text must not contain “{c}”."),
                    ));
                }
                for c in self.required_characters.chars() {
                    if !v.contains(c) {
                        return Err(pick(
                            &self.error_required_characters,
                            format!("The text must contain “{c}”."),
                        ));
                    }
                }
                for sub in &self.required_substrings {
                    if !v.contains(sub.as_str()) {
                        return Err(pick(
                            &self.error_required_substring,
                            format!("The text must contain “{sub}”."),
                        ));
                    }
                }
                if let Some(s) = &self.starts_with {
                    if !v.starts_with(s.as_str()) {
                        return Err(pick(&self.error_starts_with, format!("The text must start with “{s}”.")));
                    }
                }
                if let Some(s) = &self.ends_with {
                    if !v.ends_with(s.as_str()) {
                        return Err(pick(&self.error_ends_with, format!("The text must end with “{s}”.")));
                    }
                }
                Ok(())
            }
            InputKind::Path => {
                let meta = fs::metadata(expand_home(v)).ok();
                if self.must_exist && meta.is_none() {
                    return Err(pick(&self.error_not_exist, "This path does not exist.".into()));
                }
                if let Some(m) = &meta {
                    if self.target_folder && !m.is_dir() {
                        return Err(pick(&self.error_not_folder, "Choose a folder, not a file.".into()));
                    }
                    if !self.target_folder && !m.is_file() {
                        return Err(pick(&self.error_not_file, "Choose a file, not a folder.".into()));
                    }
                }
                if !self.target_folder {
                    let name = Path::new(v)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    let any = self.allow_extensions.is_empty() || self.allow_extensions.iter().any(|e| e == "*");
                    if !any && !self.allow_extensions.iter().any(|e| name.ends_with(e.as_str())) {
                        return Err(pick(
                            &self.error_extension,
                            format!("The file name must end with {}", self.allow_extensions.join(", ")),
                        ));
                    }
                    if let Some(hit) = self.exclude_extensions.iter().find(|e| name.ends_with(e.as_str())) {
                        return Err(pick(
                            &self.error_exclude_extension,
                            format!("Files ending with “{hit}” are not accepted."),
                        ));
                    }
                }
                Ok(())
            }
        }
    }
}

/// A free-text answer: the user types into a text box instead of picking from
/// a list. The typed value goes into `store_as`, exactly like a `choice`.
/// Every rule is optional and combinable; `validate` (a silent command, see
/// the `check` step conventions: exit 0 = accepted) may add checks that the
/// declarative rules cannot express.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextInputStep {
    pub title: String,
    #[serde(default)]
    pub message: Text,
    #[serde(default)]
    pub tone: Tone,
    /// Variable that receives the typed text.
    pub store_as: String,
    /// Grey hint inside the empty box.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Text to start from (interpolated, e.g. `"${suggested}"`).
    #[serde(default)]
    pub default: Option<String>,
    /// Refuse an empty answer (default: an empty answer is allowed and no
    /// other rule runs on it).
    #[serde(default)]
    pub required: bool,
    /// `"skippable": true` shows a "Skip" button and lets the user move on
    /// with no value (`<store_as>` empty, `<store_as>_skipped` = `"true"`).
    /// A filled answer is still fully validated. Default `false`.
    #[serde(default)]
    pub skippable: bool,
    /// Any of these characters must not appear anywhere in the text
    /// (a plain string: every character in it is forbidden).
    #[serde(default)]
    pub forbidden_characters: String,
    /// Every character in this string must appear somewhere in the text.
    #[serde(default)]
    pub required_characters: String,
    /// Text that must appear somewhere in the answer: one string, or a list
    /// of strings that must *all* appear.
    #[serde(default)]
    pub required_substring: Option<StringOrList>,
    #[serde(default)]
    pub starts_with: Option<String>,
    #[serde(default)]
    pub ends_with: Option<String>,
    /// The answer must match exactly one of these strings, character for
    /// character (one entry, two, or any number).
    #[serde(default)]
    pub exact_match: Vec<String>,
    #[serde(default)]
    pub error_required: Option<String>,
    #[serde(default)]
    pub error_forbidden_characters: Option<String>,
    #[serde(default)]
    pub error_required_characters: Option<String>,
    #[serde(default)]
    pub error_required_substring: Option<String>,
    #[serde(default)]
    pub error_starts_with: Option<String>,
    #[serde(default)]
    pub error_ends_with: Option<String>,
    #[serde(default)]
    pub error_exact_match: Option<String>,
    /// Optional silent command that judges the typed value (exit 0 =
    /// accepted). The value is in `$TUX_VAR_<STORE_AS>` (upper-case),
    /// `$TUX_VAR_VALUE`, and in `args` as `${store_as}`. Never runs as root.
    #[serde(default)]
    pub validate: Option<CommandSpec>,
    /// Shown when `validate` rejects the value (else its first output line,
    /// else a built-in message).
    #[serde(default)]
    pub error_validate: Option<String>,
    pub next: String,
    #[serde(default)]
    pub continue_label: Option<String>,
    /// Extra buttons beside "Continue".
    #[serde(default)]
    pub buttons: Vec<Button>,
}

impl TextInputStep {
    pub fn rules(&self) -> InputRules {
        let err = |o: &Option<String>| o.clone().unwrap_or_default();
        InputRules {
            kind: InputKind::Text,
            required: self.required,
            skippable: self.skippable,
            forbidden_characters: self.forbidden_characters.clone(),
            required_characters: self.required_characters.clone(),
            required_substrings: self.required_substring.as_ref().map(|r| r.as_vec()).unwrap_or_default(),
            starts_with: self.starts_with.clone(),
            ends_with: self.ends_with.clone(),
            exact_match: self.exact_match.clone(),
            error_required: err(&self.error_required),
            error_forbidden_characters: err(&self.error_forbidden_characters),
            error_required_characters: err(&self.error_required_characters),
            error_required_substring: err(&self.error_required_substring),
            error_starts_with: err(&self.error_starts_with),
            error_ends_with: err(&self.error_ends_with),
            error_exact_match: err(&self.error_exact_match),
            ..Default::default()
        }
    }
}

/// A path answer: a text box (type or paste a path) with a folder icon beside
/// it that opens the desktop's file dialog. The chosen path goes into
/// `store_as`, exactly like a `choice`. `target` is `"folder"` (default) or
/// `"file"`; for a file, `extensions` / `exclude_extensions` filter by name
/// suffix (see [`normalize_extension`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathPickerStep {
    pub title: String,
    #[serde(default)]
    pub message: Text,
    #[serde(default)]
    pub tone: Tone,
    /// Variable that receives the chosen path.
    pub store_as: String,
    /// `"folder"` (default) or `"file"`.
    #[serde(default)]
    pub target: PathTarget,
    /// File-name suffixes accepted for `target: "file"`: `"*"`/`".*"` = any,
    /// one suffix (`".jpg"`), or a list (`[".deb", ".rpm"]`). `"jpg"` and
    /// `"*.jpg"` are read as `".jpg"`. Matching is case-insensitive and by
    /// suffix, so `".tar.gz"` works. Omit for any extension. Cannot be
    /// combined with a restrictive `exclude_extensions`, and does not apply
    /// to a folder.
    #[serde(default)]
    pub extensions: Option<StringOrList>,
    /// Suffixes refused (`[".jpg", ".png"]`). Only meaningful when
    /// `extensions` is `"*"` or omitted; the native dialog cannot express
    /// this, so such a pick is refused with an error the user can correct.
    #[serde(default)]
    pub exclude_extensions: Option<StringOrList>,
    /// Refuse a path that does not exist. Default `true`: a picked or typed
    /// path must exist — and be a folder (or file) as asked — before the
    /// user can continue, so editing a picked path into a nonexistent one
    /// blocks at once. Set `"must_exist": false` only when the path may
    /// legitimately not exist yet (e.g. a folder the script will create);
    /// a path that *does* exist is still checked against `target`.
    #[serde(default = "yes")]
    pub must_exist: bool,
    /// Refuse an empty answer. Default `true` for a path picker.
    #[serde(default = "yes")]
    pub required: bool,
    /// `"skippable": true` shows a "Skip" button beside the folder icon and
    /// lets the user move on with no path (`<store_as>` empty,
    /// `<store_as>_skipped` = `"true"`), overriding `required` for the empty
    /// answer. A filled answer is still fully validated. Default `false`.
    #[serde(default)]
    pub skippable: bool,
    /// Grey hint inside the empty box.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Path to start from (interpolated, e.g. `"${suggested_dir}"`); also the
    /// folder the dialog opens in when it is a folder (or file's parent).
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub error_required: Option<String>,
    #[serde(default)]
    pub error_extension: Option<String>,
    #[serde(default)]
    pub error_exclude_extension: Option<String>,
    #[serde(default)]
    pub error_not_folder: Option<String>,
    #[serde(default)]
    pub error_not_file: Option<String>,
    #[serde(default)]
    pub error_not_exist: Option<String>,
    /// Optional silent command that judges the picked path (exit 0 =
    /// accepted), exactly as on `text_input`. Never runs as root.
    #[serde(default)]
    pub validate: Option<CommandSpec>,
    #[serde(default)]
    pub error_validate: Option<String>,
    pub next: String,
    #[serde(default)]
    pub continue_label: Option<String>,
    /// Extra buttons beside "Continue".
    #[serde(default)]
    pub buttons: Vec<Button>,
}

fn normalized_extensions(spec: &Option<StringOrList>) -> Vec<String> {
    let mut out: Vec<String> = spec
        .as_ref()
        .map(|s| s.as_vec().into_iter().filter_map(|e| normalize_extension(&e)).collect())
        .unwrap_or_default();
    out.dedup();
    out
}

impl PathPickerStep {
    pub fn rules(&self) -> InputRules {
        let err = |o: &Option<String>| o.clone().unwrap_or_default();
        InputRules {
            kind: InputKind::Path,
            required: self.required,
            skippable: self.skippable,
            target_folder: self.target == PathTarget::Folder,
            allow_extensions: normalized_extensions(&self.extensions),
            exclude_extensions: normalized_extensions(&self.exclude_extensions),
            must_exist: self.must_exist,
            error_required: err(&self.error_required),
            error_extension: err(&self.error_extension),
            error_exclude_extension: err(&self.error_exclude_extension),
            error_not_folder: err(&self.error_not_folder),
            error_not_file: err(&self.error_not_file),
            error_not_exist: err(&self.error_not_exist),
            ..Default::default()
        }
    }
}

fn one() -> u32 {
    1
}

/// Where a command's *real* progress comes from. Whatever the mode, a command
/// can also print a line `TUX_PROGRESS=42` (0–100); the store moves the bar and
/// hides that line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgressMode {
    /// The bar creeps toward the command's end (shaped by `expected_secs`)
    /// until the command finishes.
    #[default]
    Estimate,
    /// Read `NN%` from the command's own output (`curl -#`, `wget`, `rsync
    /// --info=progress2`…): the bar follows the real progress.
    Percent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    /// Shown in the progress line and in the trust summary.
    #[serde(default)]
    pub label: String,
    /// Shell text run with `sh -c` (variables arrive as `$TUX_VAR_<NAME>`;
    /// `${var}` is **not** interpolated into shell text, on purpose).
    #[serde(default)]
    pub shell: Option<Text>,
    /// Program and arguments, executed directly (no shell). `${var}` is
    /// interpolated into each element.
    #[serde(default)]
    pub argv: Option<Vec<String>>,
    /// A script file from the add-on's own folder (the folder named like the
    /// JSON without `.json`, next to it). Give the bare file name only. The file
    /// must start with a `#!` line (`#!/bin/bash`, `#!/usr/bin/env python3`…);
    /// it need not be executable.
    #[serde(default)]
    pub script: Option<String>,
    /// Arguments for `script`. `${var}` is replaced by the variable's value (one
    /// argument); `@{var}` as a whole element becomes one argument per
    /// space-separated word (what a `multiple` choice stores). Variables are also
    /// available to the script as `$TUX_VAR_<NAME>`, and `$TUX_ADDON_DIR` is its folder.
    #[serde(default)]
    pub args: Vec<String>,
    /// Run with administrator rights through polkit (`pkexec`).
    #[serde(default)]
    pub root: bool,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub when: Option<Cond>,
    /// A failing command does not fail the step.
    #[serde(default)]
    pub ignore_failure: bool,
    /// Kill the command after this many seconds (checks default to 20).
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    /// Share of the progress bar (relative to the other commands).
    #[serde(default = "one")]
    pub weight: u32,
    /// How long the command usually takes; only shapes the progress bar.
    #[serde(default)]
    pub expected_secs: Option<u64>,
    /// Overall progress of the whole add-on (0–100) once this command has
    /// finished. Absolute, so it also works across several `run` steps.
    #[serde(default)]
    pub percent: Option<u8>,
    /// How the bar moves while this command runs (see [`ProgressMode`]).
    #[serde(default)]
    pub progress: ProgressMode,
}

impl CommandSpec {
    /// A short human description for logs and the trust summary.
    pub fn describe(&self) -> String {
        if !self.label.is_empty() {
            return self.label.clone();
        }
        let raw = match (&self.shell, &self.argv, &self.script) {
            (Some(t), _, _) => t.joined(),
            (None, Some(a), _) => a.join(" "),
            (None, None, Some(f)) => std::iter::once(f.as_str()).chain(self.args.iter().map(String::as_str)).collect::<Vec<_>>().join(" "),
            _ => String::new(),
        };
        let first = raw.lines().next().unwrap_or("").trim();
        let mut out: String = first.chars().take(90).collect();
        if first.chars().count() > 90 || raw.lines().count() > 1 {
            out.push('…');
        }
        out
    }
}

// ───────────────────────────── steps ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogStep {
    pub title: String,
    #[serde(default)]
    pub message: Text,
    #[serde(default)]
    pub tone: Tone,
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceStep {
    pub title: String,
    #[serde(default)]
    pub message: Text,
    #[serde(default)]
    pub tone: Tone,
    /// Variable that receives the chosen `value`.
    pub store_as: String,
    pub options: Vec<Choice>,
    /// Option value to preselect (interpolated, e.g. `"${gpu_branch}"`).
    /// For a `multiple` choice: the values to tick, separated by spaces.
    #[serde(default)]
    pub default: Option<String>,
    /// Show check boxes: the user may tick any number of options. `store_as`
    /// then receives every ticked `value` joined with single spaces (in the
    /// order of the options), so values must not contain white space.
    /// Use it in shell as `for x in $TUX_VAR_NAME; do …; done`.
    #[serde(default)]
    pub multiple: bool,
    /// For a `multiple` choice: how many options must be ticked before
    /// "Continue" is enabled (default 0 = may continue with nothing ticked).
    #[serde(default)]
    pub min_select: u32,
    /// `"skippable": true` shows a "Skip" button: the user may move on with
    /// no choice at all (`<store_as>` empty, `<store_as>_skipped` = `"true"`;
    /// see [`skipped_var_name`]), bypassing the selection/`min_select`
    /// requirement. Default `false` — the field is required, exactly as
    /// scripts written before this key behaved.
    #[serde(default)]
    pub skippable: bool,
    /// Step to go to after a choice (unless the option has its own `goto`).
    pub next: String,
    #[serde(default)]
    pub continue_label: Option<String>,
    /// Extra buttons beside "Continue".
    #[serde(default)]
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckStep {
    /// Silent command; exit code 0 = success. Never runs as root.
    pub command: CommandSpec,
    /// Store the command's trimmed standard output in this variable
    /// (also when it fails).
    #[serde(default)]
    pub capture: Option<String>,
    pub on_success: String,
    pub on_failure: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunStep {
    pub title: String,
    #[serde(default)]
    pub message: Text,
    pub commands: Vec<CommandSpec>,
    pub on_success: String,
    /// Where to go when a command fails. Without it a generic error screen
    /// is shown.
    #[serde(default)]
    pub on_failure: Option<String>,
    /// Also write the commands' output to the terminal Tux Store was started
    /// from (handy while developing a script).
    #[serde(default)]
    pub echo: bool,
}

/// Saves what the install did, for the uninstall flow, in the install record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordStep {
    /// Values to remember (also set as variables).
    #[serde(default)]
    pub set: Vars,
    /// pacman packages installed (`${var}` allowed; split at spaces).
    #[serde(default)]
    pub packages: Vec<String>,
    /// Files or folders created: absolute, or starting with `~/`.
    #[serde(default)]
    pub files: Vec<String>,
    pub next: String,
}

/// What a finished flow means for the install record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    /// The add-on is now installed (finish with success).
    Installed,
    /// The add-on is gone: delete the record (finish with success).
    Uninstalled,
}

/// Writes a line to the terminal Tux Store was started from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintStep {
    pub text: Text,
    pub next: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub when: Cond,
    pub goto: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchStep {
    pub cases: Vec<Case>,
    pub default: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetStep {
    pub vars: Vars,
    pub next: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishStep {
    pub title: String,
    #[serde(default)]
    pub message: Text,
    #[serde(default = "yes")]
    pub success: bool,
    #[serde(default)]
    pub button: Option<String>,
    #[serde(default)]
    pub mark: Option<Mark>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    Dialog(DialogStep),
    Choice(ChoiceStep),
    TextInput(TextInputStep),
    PathPicker(PathPickerStep),
    Check(CheckStep),
    Run(RunStep),
    Branch(BranchStep),
    Set(SetStep),
    Print(PrintStep),
    Record(RecordStep),
    Finish(FinishStep),
}

// ───────────────────────────── the script ─────────────────────────────

/// Where an add-on package's thumbnail comes from. Exactly one field is set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconSource {
    /// A `.png` / `.svg` / `.ico` file **in the same folder as the JSON**
    /// (a bare file name, no path).
    #[serde(default)]
    pub file: Option<String>,
    /// A name asked from the user's icon theme (e.g. `"nvidia"`).
    #[serde(default)]
    pub theme: Option<String>,
    /// An `https://` link to a `.png` / `.svg` picture, downloaded once and cached.
    #[serde(default)]
    pub url: Option<String>,
}

/// One source, or a list tried in order until one works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IconSpec {
    One(IconSource),
    Many(Vec<IconSource>),
}

impl IconSpec {
    pub fn sources(&self) -> Vec<&IconSource> {
        match self {
            IconSpec::One(s) => vec![s],
            IconSpec::Many(v) => v.iter().collect(),
        }
    }
}

/// One screenshot source of an add-on package. Exactly one field is set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShotSource {
    /// A `.png` / `.jpg` / `.jpeg` **file name**. Looked up next to the JSON,
    /// then in `screenshots/<script-id>/` of the user's and the shipped data.
    #[serde(default)]
    pub file: Option<String>,
    /// An `https://` link to a `.png` / `.jpg` picture on a trusted host
    /// (see [`crate::remote::TRUSTED_HOSTS`]), downloaded once and cached.
    #[serde(default)]
    pub url: Option<String>,
    /// A Flathub app id (`org.mozilla.firefox`) or flathub.org link: the app's
    /// screenshots are shown, as for packages. Must be the only entry.
    #[serde(default)]
    pub flathub: Option<String>,
}

/// Most screenshots a script may declare.
pub const MAX_SCREENSHOTS: usize = 12;
pub const SHOT_EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];

/// A bare, harmless file name with an allowed screenshot extension.
pub fn is_valid_shot_file_name(f: &str) -> bool {
    !f.is_empty()
        && f.len() <= 128
        && !f.starts_with('.')
        && !f.contains(['/', '\\', '\0'])
        && f.rsplit_once('.').is_some_and(|(_, e)| SHOT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub const ICON_EXTENSIONS: [&str; 3] = ["svg", "png", "ico"];

/// A bare, harmless file name with an allowed picture extension.
pub fn is_valid_icon_file_name(f: &str) -> bool {
    !f.is_empty()
        && f.len() <= 128
        && !f.starts_with('.')
        && !f.contains(['/', '\\', '\0'])
        && f.rsplit_once('.').is_some_and(|(_, e)| ICON_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_valid_icon_url(u: &str) -> bool {
    u.len() <= 500 && u.starts_with("https://") && u.len() > 12 && !u.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn is_valid_theme_icon_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 100 && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
}

/// A number (megabytes) that is either written in the JSON or printed by a
/// command. A command runs without root and must print the number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DynNum {
    Fixed(u64),
    Command(CommandSpec),
}

impl DynNum {
    pub fn fixed(&self) -> Option<u64> {
        match self {
            DynNum::Fixed(n) => Some(*n),
            DynNum::Command(_) => None,
        }
    }
    pub fn command(&self) -> Option<&CommandSpec> {
        match self {
            DynNum::Command(c) => Some(c),
            DynNum::Fixed(_) => None,
        }
    }
}

/// A text (the version) that is either written in the JSON or printed by a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DynText {
    Fixed(String),
    Command(CommandSpec),
}

impl Default for DynText {
    fn default() -> Self {
        DynText::Fixed(String::new())
    }
}

impl DynText {
    /// The written text ("" when it comes from a command).
    pub fn fixed(&self) -> String {
        match self {
            DynText::Fixed(s) => s.clone(),
            DynText::Command(_) => String::new(),
        }
    }
    pub fn command(&self) -> Option<&CommandSpec> {
        match self {
            DynText::Command(c) => Some(c),
            DynText::Fixed(_) => None,
        }
    }
}

/// Sizes shown on the add-on package's page (estimates, in megabytes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageInfo {
    /// What will be downloaded from the internet.
    #[serde(default)]
    pub download_mb: Option<DynNum>,
    /// Space needed while installing (unpacked / built files).
    #[serde(default)]
    pub extracted_mb: Option<DynNum>,
    /// Space used once installed.
    #[serde(default)]
    pub installed_mb: Option<DynNum>,
    #[serde(default)]
    pub note: String,
}

/// A link button drawn in the top-right corner of the add-on's run window
/// (for example "Arch Wiki - NVIDIA"). Clicking it opens `url` in the
/// desktop's default browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopButton {
    /// Text on the button (1..=[`MAX_TOP_BUTTON_LABEL`] characters).
    pub label: String,
    /// `http://` or `https://` link, no white space.
    pub url: String,
    /// Only `external-link` exists today; omit it for the same result.
    #[serde(default)]
    pub icon: Option<String>,
    /// Only `top-right` exists today; omit it for the same result.
    #[serde(default)]
    pub position: Option<String>,
}

impl TopButton {
    fn validate(&self) -> Result<(), String> {
        let label = self.label.trim();
        if label.is_empty() || self.label.chars().count() > MAX_TOP_BUTTON_LABEL || self.label.chars().any(char::is_control) {
            return Err(format!("top_button label must be 1..={MAX_TOP_BUTTON_LABEL} characters without control characters"));
        }
        if !is_valid_web_url(&self.url) {
            return Err("top_button url must be an http:// or https:// link without white space".into());
        }
        if self.icon.as_deref().is_some_and(|i| i != "external-link") {
            return Err("top_button icon must be \"external-link\"".into());
        }
        if self.position.as_deref().is_some_and(|p| p != "top-right") {
            return Err("top_button position must be \"top-right\"".into());
        }
        Ok(())
    }
}

/// `http(s)://host…` with no white space or control characters (what
/// `xdg-open` may safely be handed from a script's metadata).
pub fn is_valid_web_url(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    url.len() <= MAX_URL_LEN
        && rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub schema: u32,
    /// Unique, e.g. `nvidia-drivers-id-1`.
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// The add-on's own version, or a command that prints the version of what
    /// it installs (e.g. the latest game version).
    #[serde(default)]
    pub version: DynText,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// List it on the Home page ("Tools & Scripts" shelf).
    #[serde(default)]
    pub show_on_home: bool,
    /// AppStream category id this add-on belongs to (`audio-video`,
    /// `developer-tools`, `utilities`…). Empty = not listed in Categories.
    /// Kept for files written before 0.15.0; [`Script::category_list`] adds
    /// [`Script::categories`] to it.
    #[serde(default)]
    pub category: String,
    /// Every category this add-on belongs to (since 0.15.0): AppStream ids or
    /// titles and custom add-on category ids (`<data root>/addon_categories/`), in
    /// any number and any mix. `category` above is not required when this is
    /// used.
    #[serde(default)]
    pub categories: Vec<String>,
    /// Add-on repository this add-on belongs to (since 1.5.0): the folder name
    /// below `<data root>/addon-repos/` (`ahmed-x86`). Empty = no repository.
    /// One add-on belongs to at most one repository.
    #[serde(default)]
    pub repo: String,
    /// Download / disk-space estimate for the page (format version 2).
    #[serde(default)]
    pub info: Option<StorageInfo>,
    /// How to get the thumbnail (format version 2).
    #[serde(default)]
    pub icon: Option<IconSpec>,
    /// A link button in the top-right corner of the run window (since 0.17.0).
    #[serde(default)]
    pub top_button: Option<TopButton>,
    /// Screenshots for the add-on's page (format version 2, since 0.10.0):
    /// files next to the JSON and/or links on trusted hosts, in display order.
    #[serde(default)]
    pub screenshots: Vec<ShotSource>,
    /// Package managers this add-on works with (since 0.18.0). Missing =
    /// `pacman`; `any` shows it on every backend.
    #[serde(default)]
    pub package_manager: PackageManagers,
    /// Initial variables.
    #[serde(default)]
    pub vars: Vars,
    pub start: String,
    /// Entry step of the uninstall flow (needs an install record to be offered).
    #[serde(default)]
    pub uninstall: Option<String>,
    /// Entry step of the optional update flow. When absent, an update replays
    /// the install flow with the answers saved in the receipt, without asking
    /// again.
    #[serde(default)]
    pub update: Option<String>,
    pub steps: BTreeMap<String, Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Shipped with the store (installed by the package manager).
    System,
    /// Found in the user's config directory: not trusted by default.
    User,
}

#[derive(Debug, Clone)]
pub struct LoadedScript {
    pub script: Script,
    pub origin: Origin,
    pub path: PathBuf,
}

// ───────────────────────────── validation ─────────────────────────────

/// Validate one icon declaration (the add-on's own, or an option's).
fn check_icon(icon: &IconSpec) -> Result<(), String> {
    let sources = icon.sources();
    if sources.is_empty() || sources.len() > 8 {
        return Err("icon needs 1..=8 sources".into());
    }
    for src in sources {
        let set = [src.file.is_some(), src.theme.is_some(), src.url.is_some()].iter().filter(|b| **b).count();
        if set != 1 {
            return Err("each icon source needs exactly one of file / theme / url".into());
        }
        if src.file.as_deref().is_some_and(|f| !is_valid_icon_file_name(f)) {
            return Err("icon file must be a bare .svg/.png/.ico file name in the JSON's folder".into());
        }
        if src.theme.as_deref().is_some_and(|t| !is_valid_theme_icon_name(t)) {
            return Err("invalid icon theme name".into());
        }
        if src.url.as_deref().is_some_and(|u| !is_valid_icon_url(u)) {
            return Err("icon url must be a plain https:// link".into());
        }
    }
    Ok(())
}

/// Key under which the thumbnail module knows the picture of a choice option:
/// `<script id>.opt-<16 hex digits>`. It is derived from the picture's
/// *description* (FNV-1a of its JSON), so two options with the same picture
/// share one cached file and editing the JSON never shows a stale picture.
pub fn option_icon_key(script_id: &str, icon: &IconSpec) -> String {
    let json = serde_json::to_string(icon).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in json.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{script_id}.opt-{h:016x}")
}

/// A bare file name for a script in the add-on's folder.
pub fn is_valid_addon_script_name(f: &str) -> bool {
    !f.is_empty()
        && f.len() <= 128
        && !f.starts_with('.')
        && f.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

/// A category named by a script: an AppStream id or title (`graphics`,
/// `Graphics & Photography`, `games/strategy`) or a custom add-on category id
/// (`artcraft`). Never a path, never a control character.
pub fn is_valid_category_name(c: &str) -> bool {
    let c = c.trim();
    !c.is_empty()
        && c.len() <= 80
        && c != "."
        && c != ".."
        && !c.contains("..")
        && !c.starts_with('/')
        && !c.chars().any(|ch| ch.is_control() || ch == '\\' || ch == '\0')
}

/// An add-on repository id is also its folder name below
/// `<data root>/addon-repos/`: lowercase letters, digits and `- _ . +` only,
/// and it may not start with `-` or `.`.
pub fn is_valid_repo_name(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with(['-', '.'])
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.' | b'+')
        })
}

pub fn is_valid_var_name(n: &str) -> bool {
    let mut c = n.chars();
    matches!(c.next(), Some('a'..='z'))
        && n.len() <= 48
        && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_valid_env_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

impl Script {
    /// Every category this add-on belongs to: the legacy `category` first (when
    /// non-empty), then `categories`, trimmed and without duplicates. Empty
    /// names are dropped, so an add-on without categories gives an empty list.
    pub fn category_list(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        std::iter::once(&self.category)
            .chain(self.categories.iter())
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty() && seen.insert(c.to_ascii_lowercase()))
            .collect()
    }

    /// The row shown wherever an add-on package is listed as a package
    /// (search, Home and the Categories page).
    pub fn package(&self) -> Package {
        let receipt = crate::receipt::load(&self.id);
        let installed = receipt.as_ref().is_some_and(|r| r.complete);
        let version = receipt
            .as_ref()
            .map(|r| r.installed_version.trim())
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.version.fixed());
        let installed_version = if installed { version.clone() } else { String::new() };
        Package {
            name: self.id.clone(),
            title: self.title.clone(),
            repo: "script".into(),
            version,
            description: self.description.clone(),
            installed,
            installed_version,
            update_available: false,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_SCHEMA..=SCHEMA).contains(&self.schema) {
            return Err(format!("unsupported schema {} (supported: {MIN_SCHEMA}..={SCHEMA})", self.schema));
        }
        if !is_valid_package_name(&self.id) || self.id.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(format!("invalid id {:?} (lowercase letters, digits, - _ . + only)", self.id));
        }
        if self.title.trim().is_empty() {
            return Err("title is empty".into());
        }
        self.package_manager.validate()?;
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(format!("a script needs 1..={MAX_STEPS} steps"));
        }
        for k in self.vars.keys() {
            if !is_valid_var_name(k) {
                return Err(format!("invalid variable name {k:?}"));
            }
        }
        if let Some(icon) = &self.icon {
            check_icon(icon)?;
        }
        if let Some(b) = &self.top_button {
            b.validate()?;
        }
        if self.categories.len() > 16 {
            return Err("at most 16 categories".into());
        }
        for c in self.category_list() {
            if !is_valid_category_name(&c) {
                return Err(format!("invalid category {c:?}"));
            }
        }
        if !self.repo.is_empty() && !is_valid_repo_name(&self.repo) {
            return Err(format!(
                "invalid repo {:?} (lowercase letters, digits, - _ . + only)",
                self.repo
            ));
        }
        if self.screenshots.len() > MAX_SCREENSHOTS {
            return Err(format!("at most {MAX_SCREENSHOTS} screenshots"));
        }
        for shot in &self.screenshots {
            match (&shot.file, &shot.url, &shot.flathub) {
                (Some(f), None, None) if is_valid_shot_file_name(f) => {}
                (Some(_), None, None) => return Err("screenshot file must be a bare .png/.jpg/.jpeg file name".into()),
                (None, Some(u), None) if crate::remote::is_trusted_image_url(u) => {}
                (None, Some(_), None) => return Err("screenshot url must be https:// on a trusted host (raw.githubusercontent.com, github.com, …)".into()),
                (None, None, Some(f)) if crate::remote::flathub_app_id(f).is_some() => {
                    if self.screenshots.len() > 1 {
                        return Err("a flathub screenshot source must be the only entry".into());
                    }
                }
                (None, None, Some(_)) => return Err("screenshot flathub must be an app id like org.mozilla.firefox or a flathub.org link".into()),
                _ => return Err("each screenshot needs exactly one of file / url / flathub".into()),
            }
        }
        if let Some(u) = &self.uninstall {
            self.require_step(u, "uninstall")?;
        }
        if let Some(u) = &self.update {
            self.require_step(u, "update")?;
        }
        for c in self.dynamic_commands() {
            self.check_command(c, false).map_err(|e| format!("version/info command: {e}"))?;
        }
        self.require_step(&self.start, "start")?;
        for (name, step) in &self.steps {
            self.validate_step(step).map_err(|e| format!("step {name:?}: {e}"))?;
        }
        Ok(())
    }

    /// Commands that compute the version or the sizes.
    pub fn dynamic_commands(&self) -> Vec<&CommandSpec> {
        let mut v: Vec<&CommandSpec> = Vec::new();
        v.extend(self.version.command());
        if let Some(i) = &self.info {
            for n in [&i.download_mb, &i.extracted_mb, &i.installed_mb].into_iter().flatten() {
                v.extend(n.command());
            }
        }
        v
    }

    pub fn has_dynamic_values(&self) -> bool {
        !self.dynamic_commands().is_empty()
    }

    fn require_step(&self, name: &str, what: &str) -> Result<(), String> {
        if self.steps.contains_key(name) {
            Ok(())
        } else {
            Err(format!("{what} points to unknown step {name:?}"))
        }
    }

    fn check_vars(vars: &Vars) -> Result<(), String> {
        for k in vars.keys() {
            if !is_valid_var_name(k) {
                return Err(format!("invalid variable name {k:?}"));
            }
        }
        Ok(())
    }

    fn check_cond(c: &Cond) -> Result<(), String> {
        if let Some(v) = &c.var {
            if !is_valid_var_name(v) {
                return Err(format!("invalid variable name {v:?} in condition"));
            }
            if c.eq.is_none() && c.ne.is_none() && c.one_of.is_none() {
                return Err(format!("condition on {v:?} needs eq, ne or one_of"));
            }
        } else if c.eq.is_some() || c.ne.is_some() || c.one_of.is_some() {
            return Err("eq/ne/one_of need a \"var\"".into());
        }
        for sub in c.all.iter().flatten().chain(c.any.iter().flatten()) {
            Self::check_cond(sub)?;
        }
        if let Some(n) = &c.not {
            Self::check_cond(n)?;
        }
        Ok(())
    }

    fn check_buttons(&self, buttons: &[Button]) -> Result<(), String> {
        for b in buttons {
            if b.label.trim().is_empty() {
                return Err("button without label".into());
            }
            match (&b.goto, b.exit) {
                (Some(g), false) => self.require_step(g, "button goto")?,
                (None, true) => {}
                _ => return Err(format!("button {:?} needs exactly one of goto / exit", b.label)),
            }
            Self::check_vars(&b.set)?;
        }
        Ok(())
    }

    fn check_command(&self, c: &CommandSpec, allow_root: bool) -> Result<(), String> {
        match (&c.shell, &c.argv, &c.script) {
            (Some(s), None, None) => {
                if s.joined().trim().is_empty() || s.len() > MAX_TEXT {
                    return Err("empty or oversized shell text".into());
                }
            }
            (None, Some(a), None) => {
                if a.is_empty() || a[0].trim().is_empty() {
                    return Err("argv is empty".into());
                }
            }
            (None, None, Some(f)) => {
                if !is_valid_addon_script_name(f) {
                    return Err(format!("script {f:?} must be a bare file name (no folders) of a file in the add-on's folder"));
                }
                if c.args.len() > 64 {
                    return Err("a script takes at most 64 arguments".into());
                }
            }
            _ => return Err("a command needs exactly one of shell / argv / script".into()),
        }
        if c.script.is_none() && !c.args.is_empty() {
            return Err("args only go with script".into());
        }
        if c.root && !allow_root {
            return Err("silent checks cannot run as root".into());
        }
        if c.weight == 0 {
            return Err("weight must be at least 1".into());
        }
        if c.percent.is_some_and(|p| p > 100) {
            return Err("percent must be between 0 and 100".into());
        }
        for k in c.env.keys() {
            if !is_valid_env_name(k) {
                return Err(format!("invalid environment variable name {k:?}"));
            }
        }
        if let Some(w) = &c.when {
            Self::check_cond(w)?;
        }
        Ok(())
    }

    fn validate_step(&self, step: &Step) -> Result<(), String> {
        match step {
            Step::Dialog(d) => {
                if d.buttons.is_empty() {
                    return Err("a dialog needs at least one button".into());
                }
                self.check_buttons(&d.buttons)
            }
            Step::Choice(c) => {
                if !is_valid_var_name(&c.store_as) {
                    return Err(format!("invalid store_as {:?}", c.store_as));
                }
                if c.options.is_empty() || c.options.len() > MAX_OPTIONS {
                    return Err(format!("a choice needs 1..={MAX_OPTIONS} options"));
                }
                if !c.multiple && c.min_select > 0 {
                    return Err("min_select only makes sense with \"multiple\": true".into());
                }
                if c.min_select as usize > c.options.len() {
                    return Err(format!("min_select {} is more than the {} options", c.min_select, c.options.len()));
                }
                let mut seen = HashSet::new();
                for o in &c.options {
                    if o.value.is_empty() || !seen.insert(o.value.as_str()) {
                        return Err(format!("empty or duplicate option value {:?}", o.value));
                    }
                    if c.multiple && o.value.contains(char::is_whitespace) {
                        return Err(format!(
                            "option value {:?} contains white space: in a multiple choice the values are joined with spaces",
                            o.value
                        ));
                    }
                    Self::check_vars(&o.set)?;
                    if let Some(g) = &o.goto {
                        if c.multiple {
                            return Err(format!("option {:?}: goto cannot be used in a multiple choice (use the step's next)", o.value));
                        }
                        self.require_step(g, "option goto")?;
                    }
                    if let Some(icon) = &o.icon {
                        check_icon(icon).map_err(|e| format!("option {:?}: {e}", o.value))?;
                    }
                    if let Some(v) = &o.visible_if {
                        Self::check_cond(v)?;
                    }
                    for n in &o.notes {
                        if let Some(w) = &n.when {
                            Self::check_cond(w)?;
                        }
                    }
                }
                self.require_step(&c.next, "next")?;
                self.check_buttons(&c.buttons)
            }
            Step::TextInput(t) => {
                if !is_valid_var_name(&t.store_as) {
                    return Err(format!("invalid store_as {:?}", t.store_as));
                }
                if t.exact_match.len() > 64 {
                    return Err("exact_match is limited to 64 values".into());
                }
                let mut seen = HashSet::new();
                for v in &t.exact_match {
                    if v.is_empty() || !seen.insert(v.as_str()) {
                        return Err(format!("empty or duplicate exact_match value {v:?}"));
                    }
                }
                for (what, s) in [
                    ("starts_with", &t.starts_with),
                    ("ends_with", &t.ends_with),
                ] {
                    if s.as_deref().is_some_and(|s| s.is_empty()) {
                        return Err(format!("{what} must not be empty"));
                    }
                }
                if let Some(r) = &t.required_substring {
                    if r.as_vec().iter().any(|s| s.is_empty()) {
                        return Err("required_substring must not be empty".into());
                    }
                }
                if let Some(c) = &t.validate {
                    self.check_command(c, false).map_err(|e| format!("validate command: {e}"))?;
                }
                self.require_step(&t.next, "next")?;
                self.check_buttons(&t.buttons)
            }
            Step::PathPicker(p) => {
                if !is_valid_var_name(&p.store_as) {
                    return Err(format!("invalid store_as {:?}", p.store_as));
                }
                let list = |what: &str, spec: &Option<StringOrList>| -> Result<Vec<String>, String> {
                    let Some(spec) = spec else { return Ok(Vec::new()) };
                    let raw = spec.as_vec();
                    if raw.is_empty() || raw.len() > 64 {
                        return Err(format!("{what} needs 1..=64 entries"));
                    }
                    let mut out = Vec::new();
                    for e in &raw {
                        match normalize_extension(e) {
                            Some(n) => {
                                if !out.contains(&n) {
                                    out.push(n);
                                }
                            }
                            None => return Err(format!("{what} entry {e:?} is not an extension like \".jpg\" (or \"*\" for any)")),
                        }
                    }
                    Ok(out)
                };
                let allow = list("extensions", &p.extensions)?;
                let exclude = list("exclude_extensions", &p.exclude_extensions)?;
                if exclude.contains(&"*".to_string()) {
                    return Err("exclude_extensions cannot contain \"*\" (that would forbid every file)".into());
                }
                if p.target == PathTarget::Folder && (p.extensions.is_some() || p.exclude_extensions.is_some()) {
                    return Err("extensions / exclude_extensions only apply when \"target\" is \"file\"".into());
                }
                if !exclude.is_empty() && allow.iter().any(|e| e != "*") {
                    return Err("exclude_extensions only makes sense when extensions is \"*\" or omitted (otherwise the allow list already says what is accepted)".into());
                }
                if let Some(c) = &p.validate {
                    self.check_command(c, false).map_err(|e| format!("validate command: {e}"))?;
                }
                self.require_step(&p.next, "next")?;
                self.check_buttons(&p.buttons)
            }
            Step::Check(c) => {
                self.check_command(&c.command, false)?;
                if let Some(v) = &c.capture {
                    if !is_valid_var_name(v) {
                        return Err(format!("invalid capture variable {v:?}"));
                    }
                }
                self.require_step(&c.on_success, "on_success")?;
                self.require_step(&c.on_failure, "on_failure")
            }
            Step::Run(r) => {
                if r.commands.is_empty() || r.commands.len() > MAX_COMMANDS {
                    return Err(format!("a run step needs 1..={MAX_COMMANDS} commands"));
                }
                for c in &r.commands {
                    self.check_command(c, true)?;
                }
                self.require_step(&r.on_success, "on_success")?;
                if let Some(f) = &r.on_failure {
                    self.require_step(f, "on_failure")?;
                }
                Ok(())
            }
            Step::Branch(b) => {
                for c in &b.cases {
                    Self::check_cond(&c.when)?;
                    self.require_step(&c.goto, "case goto")?;
                }
                self.require_step(&b.default, "default")
            }
            Step::Set(s) => {
                Self::check_vars(&s.vars)?;
                self.require_step(&s.next, "next")
            }
            Step::Print(p) => {
                if p.text.len() > MAX_TEXT {
                    return Err("print text is too long".into());
                }
                self.require_step(&p.next, "next")
            }
            Step::Record(r) => {
                Self::check_vars(&r.set)?;
                if r.packages.len() > 200 || r.files.len() > 200 {
                    return Err("a record step is limited to 200 packages and 200 files".into());
                }
                self.require_step(&r.next, "next")
            }
            Step::Finish(_) => Ok(()),
        }
    }

    /// Every picture declared by a choice option: `(key, step, option index,
    /// picture)`. Both the thumbnail module (to find the picture) and the
    /// script engine (to tell the UI which key to ask for) use this list, so
    /// they always agree on the keys.
    pub fn option_icons(&self) -> Vec<(String, &str, usize, &IconSpec)> {
        let mut out = Vec::new();
        for (name, step) in &self.steps {
            if let Step::Choice(c) = step {
                for (i, o) in c.options.iter().enumerate() {
                    if let Some(icon) = &o.icon {
                        out.push((option_icon_key(&self.id, icon), name.as_str(), i, icon));
                    }
                }
            }
        }
        out
    }

    /// Descriptions of every command that asks for administrator rights, in
    /// step-name order. Shown before running scripts that are not shipped
    /// with the store.
    pub fn root_command_summaries(&self) -> Vec<String> {
        let mut out = Vec::new();
        for step in self.steps.values() {
            if let Step::Run(r) = step {
                out.extend(r.commands.iter().filter(|c| c.root).map(CommandSpec::describe));
            }
        }
        out
    }

    /// Does a search `needle` (already normalised) match this script?
    pub fn matches(&self, needle: &str, normalize: impl Fn(&str) -> String) -> bool {
        normalize(&self.id).contains(needle)
            || normalize(&self.title).contains(needle)
            || normalize(&self.description).contains(needle)
            || self.keywords.iter().any(|k| normalize(k).contains(needle))
    }
}

// ───────────────────────────── variables ─────────────────────────────

/// Replace `${name}` with the variable's value (unknown → empty). `$$` is a
/// literal `$`. Text without `${` is returned unchanged.
pub fn interpolate(s: &str, vars: &Vars) -> String {
    if !s.contains('$') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(t) = tail.strip_prefix("$$") {
            out.push('$');
            rest = t;
        } else if let Some(t) = tail.strip_prefix("${") {
            match t.find('}') {
                Some(end) if t[..end].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') => {
                    out.push_str(vars.get(&t[..end]).map(String::as_str).unwrap_or(""));
                    rest = &t[end + 1..];
                }
                _ => {
                    out.push_str("${");
                    rest = t;
                }
            }
        } else {
            out.push('$');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Evaluate a condition (see [`Cond`]).
pub fn eval(c: &Cond, vars: &Vars) -> bool {
    let value = c.var.as_ref().map(|v| vars.get(v).map(String::as_str).unwrap_or(""));
    if let Some(v) = value {
        if let Some(eq) = &c.eq {
            if v != interpolate(eq, vars) {
                return false;
            }
        }
        if let Some(ne) = &c.ne {
            if v == interpolate(ne, vars) {
                return false;
            }
        }
        if let Some(list) = &c.one_of {
            if !list.iter().any(|x| interpolate(x, vars) == v) {
                return false;
            }
        }
    }
    if let Some(all) = &c.all {
        if !all.iter().all(|x| eval(x, vars)) {
            return false;
        }
    }
    if let Some(any) = &c.any {
        if !any.iter().any(|x| eval(x, vars)) {
            return false;
        }
    }
    if let Some(n) = &c.not {
        if eval(n, vars) {
            return false;
        }
    }
    true
}

// ───────────────────────────── loading ─────────────────────────────

/// Parse and validate one file.
pub fn load_file(path: &Path) -> Result<Script, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("file is larger than {MAX_FILE_BYTES} bytes"));
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let script: Script = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    script.validate()?;
    Ok(script)
}

/// Every valid script of `dir` (sorted by file name). Invalid files are
/// logged and skipped; a missing directory is not an error.
pub fn load_dir(dir: &Path, origin: Origin) -> Vec<LoadedScript> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    let mut out = Vec::new();
    for path in files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
        match load_file(&path) {
            Ok(script) => out.push(LoadedScript { script, origin, path }),
            Err(e) => log::warn!("script {}: {e}", path.display()),
        }
    }
    out
}

/// Shipped scripts first, then the user's. The first script with a given id
/// wins, so a user file can never replace a shipped script.
pub fn load_all() -> Vec<LoadedScript> {
    let mut all = load_dir(&crate::paths::system_scripts_dir(), Origin::System);
    all.extend(load_dir(&crate::paths::user_scripts_dir(), Origin::User));
    let mut seen = HashSet::new();
    all.retain(|s| {
        let fresh = seen.insert(s.script.id.clone());
        if !fresh {
            log::warn!("script {}: duplicate id {:?} ignored", s.path.display(), s.script.id);
        }
        fresh
    });
    all
}

/// `(path, modified, length)` of every script file — what [`load_all_cached`]
/// compares to decide whether anything changed on disk.
type ScriptSignature = Vec<(PathBuf, Option<std::time::SystemTime>, u64)>;

fn script_signature() -> ScriptSignature {
    let mut sig = ScriptSignature::new();
    for dir in [
        crate::paths::system_scripts_dir(),
        crate::paths::user_scripts_dir(),
    ] {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                if let Ok(meta) = entry.metadata() {
                    sig.push((path, meta.modified().ok(), meta.len()));
                }
            }
        }
    }
    sig.sort();
    sig
}

/// [`load_all`] for per-request callers (screenshots, icon lookups): the parsed
/// scripts are reused while no script file was added, removed or modified, so
/// asking for one add-on no longer re-parses all of them. A changed file is
/// picked up on the next call, exactly like [`load_all`].
pub fn load_all_cached() -> Vec<LoadedScript> {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(ScriptSignature, Vec<LoadedScript>)>> = Mutex::new(None);
    let sig = script_signature();
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached_sig, scripts)) = guard.as_ref() {
        if *cached_sig == sig {
            return scripts.clone();
        }
    }
    let scripts = load_all();
    *guard = Some((sig, scripts.clone()));
    scripts
}

/// [`load_all_cached`] restricted to the add-ons that work with `kind`.
pub fn load_all_for_cached(kind: BackendKind) -> Vec<LoadedScript> {
    load_all_cached()
        .into_iter()
        .filter(|l| l.script.package_manager.supports(kind))
        .collect()
}

/// Like [`load_all`], but only the add-ons that work with `kind`. Every place
/// that lists scripts (search, Home, Categories, the engine) uses this so a
/// `pacman` add-on never appears while the active manager is apt or dnf.
pub fn load_all_for(kind: BackendKind) -> Vec<LoadedScript> {
    load_all().into_iter().filter(|l| l.script.package_manager.supports(kind)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vars {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn sample() -> Script {
        serde_json::from_str(
            r#"{
              "schema": 1, "id": "demo-1", "title": "Demo", "start": "a",
              "steps": {
                "a": {"type":"dialog","title":"Hi","message":["l1","l2"],
                      "buttons":[{"label":"Go","goto":"b"},{"label":"No","exit":true}]},
                "b": {"type":"finish","title":"Done"}
              }}"#,
        )
        .unwrap()
    }

    #[test]
    fn package_manager_defaults_to_pacman_and_filters_by_backend() {
        let s: Script = serde_json::from_str(
            r#"{"schema":2,"id":"old-1","title":"Old","start":"a","steps":{"a":{"type":"finish","title":"Done"}}}"#,
        )
        .unwrap();
        s.validate().unwrap();
        assert_eq!(s.package_manager.as_slice(), [PackageManager::Pacman]);
        for kind in [BackendKind::Pacman, BackendKind::Libalpm] {
            assert!(s.package_manager.supports(kind), "{kind:?}");
        }
        for kind in [BackendKind::Apt, BackendKind::Dnf, BackendKind::None] {
            assert!(!s.package_manager.supports(kind), "{kind:?}");
        }

        let parse = |json: &str| -> PackageManagers { serde_json::from_str(json).unwrap() };
        assert_eq!(parse(r#""any""#).as_slice(), [PackageManager::Any]);
        assert_eq!(
            parse(r#"["pacman","apt"]"#).as_slice(),
            [PackageManager::Pacman, PackageManager::Apt]
        );
        let any = parse(r#""any""#);
        assert!(any.supports(BackendKind::Apt));
        assert!(any.supports(BackendKind::Dnf));
        assert!(any.supports(BackendKind::None));
        let both = parse(r#"["apt","dnf"]"#);
        assert!(both.supports(BackendKind::Apt));
        assert!(both.supports(BackendKind::Dnf));
        assert!(!both.supports(BackendKind::Pacman));
    }

    #[test]
    fn package_manager_rejects_bad_lists() {
        for bad in [
            r#"[]"#,
            r#"["pacman","apt","dnf","any"]"#,
            r#"["pacman","pacman"]"#,
            r#"["any","apt"]"#,
            r#""brew""#,
        ] {
            assert!(serde_json::from_str::<PackageManagers>(bad).is_err()
                || serde_json::from_str::<PackageManagers>(bad)
                    .unwrap()
                    .validate()
                    .is_err(), "{bad}");
        }
    }

    #[test]
    fn top_button_is_optional_and_validated() {
        let mut s = sample();
        assert!(s.top_button.is_none());
        s.validate().unwrap();

        let btn = |label: &str, url: &str, icon: Option<&str>, pos: Option<&str>| TopButton {
            label: label.into(),
            url: url.into(),
            icon: icon.map(Into::into),
            position: pos.map(Into::into),
        };
        s.top_button = Some(btn("Arch Wiki - NVIDIA", "https://wiki.archlinux.org/title/NVIDIA", Some("external-link"), Some("top-right")));
        s.validate().unwrap();
        s.top_button = Some(btn("Docs", "http://example.org/x", None, None));
        s.validate().unwrap();

        for bad in [
            btn("", "https://example.org", None, None),
            btn(&"x".repeat(MAX_TOP_BUTTON_LABEL + 1), "https://example.org", None, None),
            btn("Docs", "javascript:alert(1)", None, None),
            btn("Docs", "file:///etc/passwd", None, None),
            btn("Docs", "https://", None, None),
            btn("Docs", "https:///x", None, None),
            btn("Docs", "https://a b", None, None),
            btn("Docs", "https://example.org", Some("star"), None),
            btn("Docs", "https://example.org", None, Some("bottom-left")),
        ] {
            s.top_button = Some(bad.clone());
            assert!(s.validate().is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn top_button_parses_from_json() {
        let s: Script = serde_json::from_str(
            r#"{ "schema": 2, "id": "demo-1", "title": "Demo", "start": "a",
                 "top_button": {"label": "Arch Wiki - NVIDIA", "url": "https://wiki.archlinux.org/title/NVIDIA",
                                "icon": "external-link", "position": "top-right"},
                 "steps": {"a": {"type":"finish","title":"Done"}} }"#,
        )
        .unwrap();
        s.validate().unwrap();
        assert_eq!(s.top_button.unwrap().label, "Arch Wiki - NVIDIA");
        // an unknown key inside top_button is a typo, not silently ignored
        assert!(serde_json::from_str::<Script>(
            r#"{ "schema": 2, "id": "d", "title": "D", "start": "a",
                 "top_button": {"label": "x", "url": "https://x.org", "colour": "red"},
                 "steps": {"a": {"type":"finish","title":"Done"}} }"#
        )
        .is_err());
    }

    #[test]
    fn valid_script_loads() {
        let s = sample();
        s.validate().unwrap();
        match &s.steps["a"] {
            Step::Dialog(d) => assert_eq!(d.message.joined(), "l1\nl2"),
            _ => panic!(),
        }
    }

    #[test]
    fn category_is_optional_and_parsed() {
        assert_eq!(sample().category, "");
        assert!(sample().category_list().is_empty());
        let s: Script = serde_json::from_str(
            r#"{"schema":1,"id":"x","title":"t","category":"utilities","start":"a",
                "steps":{"a":{"type":"finish","title":"t"}}}"#,
        )
        .unwrap();
        assert_eq!(s.category, "utilities");
        assert_eq!(s.category_list(), vec!["utilities"]);
    }

    #[test]
    fn categories_list_is_merged_and_deduplicated() {
        let s: Script = serde_json::from_str(
            r#"{"schema":2,"id":"x","title":"t","category":"graphics",
                "categories":["artcraft"," Graphics ","graphics",""],"start":"a",
                "steps":{"a":{"type":"finish","title":"t"}}}"#,
        )
        .unwrap();
        assert_eq!(s.category_list(), vec!["graphics", "artcraft"]);
        s.validate().unwrap();
    }

    #[test]
    fn invalid_category_is_rejected() {
        let mut s = sample();
        s.categories = vec!["bad\nname".into()];
        assert!(s.validate().is_err());
        s.categories = vec!["../escape".into()];
        assert!(s.validate().is_err());
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let r = serde_json::from_str::<Script>(
            r#"{"schema":1,"id":"x","title":"t","start":"a","oops":1,"steps":{}}"#,
        );
        assert!(r.is_err());
        let r = serde_json::from_str::<Script>(
            r#"{"schema":1,"id":"x","title":"t","start":"a","steps":{"a":{"type":"finish","title":"t","mesage":"x"}}}"#,
        );
        assert!(r.is_err());
    }

    #[test]
    fn dangling_goto_is_rejected() {
        let mut s = sample();
        if let Some(Step::Dialog(d)) = s.steps.get_mut("a") {
            d.buttons[0].goto = Some("nowhere".into());
        }
        assert!(s.validate().unwrap_err().contains("nowhere"));
    }

    #[test]
    fn update_flow_is_optional_and_must_exist() {
        let mut s = sample();
        assert!(s.update.is_none());
        s.validate().unwrap();
        s.update = Some("nowhere".into());
        assert!(s.validate().unwrap_err().contains("update"));
        s.update = Some("b".into());
        s.validate().unwrap();
    }

    #[test]
    fn checks_cannot_be_root() {
        let r: Script = serde_json::from_str(
            r#"{"schema":1,"id":"x","title":"t","start":"a","steps":{
              "a":{"type":"check","command":{"argv":["true"],"root":true},"on_success":"b","on_failure":"b"},
              "b":{"type":"finish","title":"t"}}}"#,
        )
        .unwrap();
        assert!(r.validate().is_err());
    }

    #[test]
    fn command_needs_exactly_one_form() {
        let r: Script = serde_json::from_str(
            r#"{"schema":1,"id":"x","title":"t","start":"a","steps":{
              "a":{"type":"run","title":"t","commands":[{"argv":["true"],"shell":"true"}],"on_success":"b"},
              "b":{"type":"finish","title":"t"}}}"#,
        )
        .unwrap();
        assert!(r.validate().is_err());
    }

    #[test]
    fn interpolation() {
        let v = vars(&[("a", "1"), ("b_2", "two")]);
        assert_eq!(interpolate("x${a}y${b_2}z", &v), "x1ytwoz");
        assert_eq!(interpolate("${missing}!", &v), "!");
        assert_eq!(interpolate("cost $$5 ${a", &v), "cost $5 ${a");
        assert_eq!(interpolate("plain", &v), "plain");
    }

    #[test]
    fn conditions() {
        let v = vars(&[("gpu", "580xx"), ("pick", "open")]);
        let c: Cond = serde_json::from_str(r#"{"var":"pick","ne":"${gpu}"}"#).unwrap();
        assert!(eval(&c, &v));
        let c: Cond = serde_json::from_str(
            r#"{"all":[{"var":"gpu","one_of":["open","580xx"]},{"not":{"var":"pick","eq":"580xx"}}]}"#,
        )
        .unwrap();
        assert!(eval(&c, &v));
        let c: Cond = serde_json::from_str(r#"{"var":"nothing","eq":""}"#).unwrap();
        assert!(eval(&c, &v));
        let c: Cond = serde_json::from_str(r#"{"any":[{"var":"gpu","eq":"x"},{"var":"pick","eq":"y"}]}"#).unwrap();
        assert!(!eval(&c, &v));
    }

    #[test]
    fn schema_one_and_two_load_and_percent_is_checked() {
        let mk = |schema: u32, pct: u32| -> Result<(), String> {
            let s: Script = serde_json::from_str(&format!(
                r#"{{"schema":{schema},"id":"x","title":"t","start":"a","steps":{{
                  "a":{{"type":"run","title":"t","commands":[{{"argv":["true"],"percent":{pct}}}],"on_success":"b"}},
                  "b":{{"type":"finish","title":"t"}}}}}}"#
            ))
            .unwrap();
            s.validate()
        };
        assert!(mk(1, 50).is_ok());
        assert!(mk(2, 100).is_ok());
        assert!(mk(3, 50).is_err());
        let r: Result<Script, _> = serde_json::from_str(
            r#"{"schema":2,"id":"x","title":"t","start":"a","steps":{"a":{"type":"run","title":"t","commands":[{"argv":["true"],"percent":300}],"on_success":"a"}}}"#,
        );
        assert!(r.is_err(), "300 does not fit u8");
    }

    #[test]
    fn icon_sources_are_checked() {
        let mk = |icon: &str| -> Result<(), String> {
            let s: Script = serde_json::from_str(&format!(
                r#"{{"schema":2,"id":"x","title":"t","start":"a","icon":{icon},"steps":{{"a":{{"type":"finish","title":"t"}}}}}}"#
            ))
            .unwrap();
            s.validate()
        };
        assert!(mk(r#"{"file":"logo.svg"}"#).is_ok());
        assert!(mk(r#"[{"file":"logo.png"},{"theme":"nvidia"},{"url":"https://example.com/a.svg"}]"#).is_ok());
        assert!(mk(r#"{"file":"../logo.svg"}"#).is_err());
        assert!(mk(r#"{"file":"sub/logo.svg"}"#).is_err());
        assert!(mk(r#"{"file":"logo.exe"}"#).is_err());
        assert!(mk(r#"{"url":"http://example.com/a.svg"}"#).is_err());
        assert!(mk(r#"{"url":"https://a b"}"#).is_err());
        assert!(mk(r#"{"file":"a.svg","theme":"x"}"#).is_err());
        assert!(mk(r#"{}"#).is_err());
    }

    #[test]
    fn screenshot_sources_are_checked() {
        let mk = |shots: &str| -> Result<(), String> {
            let s: Script = serde_json::from_str(&format!(
                r#"{{"schema":2,"id":"x","title":"t","start":"a","screenshots":{shots},"steps":{{"a":{{"type":"finish","title":"t"}}}}}}"#
            ))
            .unwrap();
            s.validate()
        };
        assert!(mk("[]").is_ok());
        assert!(mk(r#"[{"file":"a-1.png"},{"url":"https://raw.githubusercontent.com/a/b/c.jpg"}]"#).is_ok());
        assert!(mk(r#"[{"file":"../a.png"}]"#).is_err());
        assert!(mk(r#"[{"file":"a.svg"}]"#).is_err());
        assert!(mk(r#"[{"url":"https://evil.com/a.png"}]"#).is_err());
        assert!(mk(r#"[{"url":"http://github.com/a.png"}]"#).is_err());
        assert!(mk(r#"[{"file":"a.png","url":"https://github.com/a.png"}]"#).is_err());
        assert!(mk(r#"[{}]"#).is_err());
        assert!(mk(r#"[{"flathub":"org.mozilla.firefox"}]"#).is_ok());
        assert!(mk(r#"[{"flathub":"https://flathub.org/en/apps/org.mozilla.firefox"}]"#).is_ok());
        assert!(mk(r#"[{"flathub":"bad id!"}]"#).is_err());
        assert!(mk(r#"[{"flathub":"org.a.b"},{"file":"a.png"}]"#).is_err(), "flathub cannot be mixed");
        let many = format!("[{}]", vec![r#"{"file":"a.png"}"#; MAX_SCREENSHOTS + 1].join(","));
        assert!(mk(&many).is_err());
    }

    #[test]
    fn var_names() {
        assert!(is_valid_var_name("gpu_branch"));
        assert!(!is_valid_var_name("Gpu"));
        assert!(!is_valid_var_name("1a"));
        assert!(!is_valid_var_name("a-b"));
    }

    #[test]
    fn root_summary() {
        let r: Script = serde_json::from_str(
            r#"{"schema":1,"id":"x","title":"t","start":"a","steps":{
              "a":{"type":"run","title":"t","commands":[
                 {"label":"Install things","shell":"pacman -S x","root":true},
                 {"argv":["echo","hi"]}],"on_success":"b"},
              "b":{"type":"finish","title":"t"}}}"#,
        )
        .unwrap();
        r.validate().unwrap();
        assert_eq!(r.root_command_summaries(), vec!["Install things".to_string()]);
    }

    fn choice_script(extra: &str, options: &str) -> Result<Script, String> {
        let s: Script = serde_json::from_str(&format!(
            r#"{{"schema":2,"id":"multi-1","title":"t","start":"pick","steps":{{
              "pick":{{"type":"choice","title":"t","store_as":"chosen","next":"end"{extra},"options":[{options}]}},
              "end":{{"type":"finish","title":"t"}}}}}}"#
        ))
        .map_err(|e| e.to_string())?;
        s.validate().map(|_| s)
    }

    #[test]
    fn multiple_choice_rules() {
        let two = r#"{"value":"a","label":"A"},{"value":"b","label":"B"}"#;
        assert!(choice_script(r#","multiple":true,"min_select":1"#, two).is_ok());
        // min_select needs multiple, and cannot exceed the number of options
        assert!(choice_script(r#","min_select":1"#, two).is_err());
        assert!(choice_script(r#","multiple":true,"min_select":3"#, two).is_err());
        // values are joined with spaces, so they cannot hold white space
        assert!(choice_script(r#","multiple":true"#, r#"{"value":"a b","label":"A"}"#).is_err());
        assert!(choice_script("", r#"{"value":"a b","label":"A"}"#).is_ok());
        // an option cannot jump somewhere on its own when several are picked
        let goto = r#"{"value":"a","label":"A","goto":"end"}"#;
        assert!(choice_script(r#","multiple":true"#, goto).is_err());
        assert!(choice_script("", goto).is_ok());
    }

    #[test]
    fn option_icons_are_validated_and_keyed_by_content() {
        let ok = r#"{"value":"a","label":"A","icon":{"theme":"firefox"}},
                    {"value":"b","label":"B","icon":[{"file":"b.svg"},{"url":"https://example.org/b.png"}]},
                    {"value":"c","label":"C","icon":{"theme":"firefox"}},
                    {"value":"d","label":"D"}"#;
        let s = choice_script("", ok).unwrap();
        let icons = s.option_icons();
        assert_eq!(icons.len(), 3, "only options that declare a picture");
        assert_eq!((icons[0].1, icons[0].2), ("pick", 0));
        assert_eq!(icons[0].0, icons[2].0, "same picture, same key");
        assert_ne!(icons[0].0, icons[1].0);
        assert!(icons[0].0.starts_with("multi-1.opt-"));
        assert!(crate::text::is_valid_package_name(&icons[0].0), "the thumbnail module only answers valid names");
        assert_eq!(icons[0].0, option_icon_key("multi-1", icons[0].3), "stable between runs");

        assert!(choice_script("", r#"{"value":"a","label":"A","icon":{"file":"../x.svg"}}"#).is_err());
        assert!(choice_script("", r#"{"value":"a","label":"A","icon":{"theme":"x","url":"https://example.org/x.png"}}"#).is_err());
        assert!(choice_script("", r#"{"value":"a","label":"A","icon":{"url":"http://example.org/x.png"}}"#).is_err());
    }

    #[test]
    fn script_commands_are_validated() {
        let mk = |cmd: &str| -> Result<(), String> {
            let s: Script = serde_json::from_str(&format!(
                r#"{{"schema":2,"id":"x","title":"t","start":"a","steps":{{
                  "a":{{"type":"run","title":"t","commands":[{cmd}],"on_success":"b"}},
                  "b":{{"type":"finish","title":"t"}}}}}}"#
            ))
            .map_err(|e| e.to_string())?;
            s.validate()
        };
        assert!(mk(r#"{"script":"install.sh","args":["--x","${a}","@{b}"]}"#).is_ok());
        assert!(mk(r#"{"script":"../install.sh"}"#).is_err());
        assert!(mk(r#"{"script":"sub/install.sh"}"#).is_err());
        assert!(mk(r#"{"script":".hidden"}"#).is_err());
        assert!(mk(r#"{"script":"a.sh","shell":"true"}"#).is_err());
        assert!(mk(r#"{"shell":"true","args":["x"]}"#).is_err());
    }

    #[test]
    fn progress_mode_parses() {
        let mk = |p: &str| -> Result<Script, String> {
            let s: Script = serde_json::from_str(&format!(
                r#"{{"schema":2,"id":"x","title":"t","start":"a","steps":{{
                  "a":{{"type":"run","title":"t","commands":[{{"argv":["true"]{p}}}],"on_success":"b"}},
                  "b":{{"type":"finish","title":"t"}}}}}}"#
            ))
            .map_err(|e| e.to_string())?;
            s.validate().map(|_| s)
        };
        assert!(mk("").is_ok());
        assert!(mk(r#","progress":"percent""#).is_ok());
        assert!(mk(r#","progress":"estimate""#).is_ok());
        assert!(mk(r#","progress":"magic""#).is_err());
    }

    fn input_script(step: &str) -> Result<Script, String> {
        let s: Script = serde_json::from_str(&format!(
            r#"{{"schema":2,"id":"in-1","title":"t","start":"ask","steps":{{
              "ask":{step},
              "end":{{"type":"finish","title":"t"}}}}}}"#
        ))
        .map_err(|e| e.to_string())?;
        s.validate().map(|_| s)
    }

    #[test]
    fn text_input_rules_validate_and_report() {
        let s = input_script(
            r#"{"type":"text_input","title":"Code","store_as":"code","next":"end",
               "required":true,"forbidden_characters":"/ ","required_characters":"@",
               "required_substring":"tux","starts_with":"hey-","ends_with":"!",
               "error_starts_with":"Must start with hey- please."}"#,
        )
        .unwrap();
        let Step::TextInput(t) = &s.steps["ask"] else { panic!("text_input step") };
        let r = t.rules();
        assert!(r.validate("hey-me@tux!").is_ok());
        assert_eq!(r.validate("").unwrap_err(), "Please enter a value.");
        assert!(r.validate("hey-me@tux").unwrap_err().contains("must end with"));
        assert!(r.validate("me@tux!").unwrap_err().contains("hey-"), "custom message wins");
        assert!(r.validate("hey-m/e@tux!").unwrap_err().contains("must not contain"));
        assert!(r.validate("hey-me!").unwrap_err().contains("must contain “@”"));
        assert!(r.validate("hey-me@x!").unwrap_err().contains("must contain “tux”"));
    }

    #[test]
    fn text_input_exact_match_and_optional_empty() {
        let s = input_script(
            r#"{"type":"text_input","title":"Colour","store_as":"colour","next":"end","exact_match":["blue"]}"#,
        )
        .unwrap();
        let Step::TextInput(t) = &s.steps["ask"] else { panic!() };
        let r = t.rules();
        assert!(r.validate("blue").is_ok(), "one allowed value");
        assert!(r.validate("Blue").is_err(), "exact means exact");
        assert!(r.validate("").is_ok(), "not required: empty skips the rules");

        let s = input_script(
            r#"{"type":"text_input","title":"Colour","store_as":"colour","next":"end","exact_match":["blue","sky","red"]}"#,
        )
        .unwrap();
        let Step::TextInput(t) = &s.steps["ask"] else { panic!() };
        assert!(t.rules().validate("sky").is_ok());
        assert!(t.rules().validate("green").is_err());

        // empty or duplicate whitelist entries are author errors
        assert!(input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end","exact_match":[""]}"#).is_err());
        assert!(input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end","exact_match":["a","a"]}"#).is_err());
        assert!(input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end","starts_with":""}"#).is_err());
        // a validate command is a silent check: never root
        assert!(input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end","validate":{"shell":"true","root":true}}"#).is_err());
        assert!(input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end","validate":{"shell":"true"}}"#).is_ok());
        // unknown keys stay errors on the new steps too
        assert!(input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end","exact_mach":["a"]}"#).is_err());
    }

    #[test]
    fn extension_forms_normalise() {
        for (raw, want) in [
            ("*", "*"),
            (".*", "*"),
            (".JPG", ".jpg"),
            ("jpg", ".jpg"),
            ("*.AppImage", ".appimage"),
            (".tar.gz", ".tar.gz"),
        ] {
            assert_eq!(normalize_extension(raw).as_deref(), Some(want), "{raw}");
        }
        for bad in ["", ".", "/", "a/b.jpg", "a b.jpg", "*."] {
            assert_eq!(normalize_extension(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn path_picker_extension_forms() {
        let rules = |step: &str| -> InputRules {
            let s = input_script(step).unwrap();
            match &s.steps["ask"] {
                Step::PathPicker(p) => p.rules(),
                other => panic!("path_picker, got {other:?}"),
            }
        };
        // "*" / omitted accept anything; the single, list and exclude forms.
        // (must_exist:false here — these guard the *name* rules on fake paths;
        // existence itself has its own test below.)
        let any = rules(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":"*","must_exist":false,"next":"end"}"#);
        assert!(any.validate("/tmp/a.txt").is_ok() && any.validate("/tmp/noext").is_ok());
        let one = rules(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":".jpg","must_exist":false,"next":"end"}"#);
        assert!(one.validate("/tmp/a.JPG").is_ok());
        assert!(one.validate("/tmp/a.png").is_err());
        let many = rules(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":[".AppImage",".deb"],"must_exist":false,"next":"end"}"#);
        assert!(many.validate("/tmp/a.deb").is_ok() && many.validate("/tmp/a.rpm").is_err());
        let excl = rules(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":"*","exclude_extensions":[".jpg",".png"],"must_exist":false,"next":"end"}"#);
        assert!(excl.validate("/tmp/a.gif").is_ok());
        assert!(excl.validate("/tmp/a.png").is_err());
        let excl2 = rules(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","exclude_extensions":".jpg","must_exist":false,"next":"end"}"#);
        assert!(excl2.validate("/tmp/a.jpg").is_err() && excl2.validate("/tmp/a.txt").is_ok());

        // restrictive allow + exclude is ambiguous: rejected at load time
        assert!(input_script(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":".jpg","exclude_extensions":[".png"],"next":"end"}"#).is_err());
        // extensions on a folder are an author mistake
        assert!(input_script(r#"{"type":"path_picker","title":"t","store_as":"f","target":"folder","extensions":".jpg","next":"end"}"#).is_err());
        assert!(input_script(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":"a/b","next":"end"}"#).is_err());
        assert!(input_script(r#"{"type":"path_picker","title":"t","store_as":"f","target":"directory","next":"end"}"#).is_err());
    }

    #[test]
    fn path_picker_checks_kind_existence_and_required() {
        let s = input_script(
            r#"{"type":"path_picker","title":"t","store_as":"f","target":"folder","must_exist":true,"next":"end"}"#,
        )
        .unwrap();
        let Step::PathPicker(p) = &s.steps["ask"] else { panic!() };
        let r = p.rules();
        assert!(r.required, "a path picker is required by default");
        let dir = std::env::temp_dir();
        let file = dir.join("tux-input-rules-test.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(r.validate(&dir.to_string_lossy()).is_ok());
        assert!(r.validate(&file.to_string_lossy()).unwrap_err().contains("folder"));
        assert!(r.validate("/definitely/not/here-tux").unwrap_err().contains("does not exist"));
        assert!(r.validate("").is_err());
        // Existence is the default: omitting must_exist still refuses a
        // nonexistent (e.g. edited-after-picking) path, whatever the target.
        let s = input_script(r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","next":"end"}"#).unwrap();
        let Step::PathPicker(p) = &s.steps["ask"] else { panic!() };
        assert!(p.must_exist && p.rules().must_exist, "must_exist defaults to true");
        assert!(p.rules().validate("/definitely/not/here-tux.obj").unwrap_err().contains("does not exist"));
        assert!(p.rules().validate(&file.to_string_lossy()).is_ok());
        // only an explicit must_exist:false lets a not-yet-created path through
        let s = input_script(r#"{"type":"path_picker","title":"t","store_as":"f","target":"folder","must_exist":false,"next":"end"}"#).unwrap();
        let Step::PathPicker(p) = &s.steps["ask"] else { panic!() };
        assert!(p.rules().validate("/some/future/folder").is_ok());
        assert!(p.rules().validate(&file.to_string_lossy()).is_err());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn skippable_defaults_to_required_and_only_excuses_empty() {
        // Omitted on every field type: not skippable (existing behaviour).
        let s = input_script(r#"{"type":"choice","title":"t","store_as":"c","next":"end","options":[{"value":"a","label":"A"}]}"#).unwrap();
        let Step::Choice(c) = &s.steps["ask"] else { panic!() };
        assert!(!c.skippable);
        let s = input_script(r#"{"type":"text_input","title":"t","store_as":"c","next":"end"}"#).unwrap();
        let Step::TextInput(t) = &s.steps["ask"] else { panic!() };
        assert!(!t.skippable);

        // Skippable: blank accepts, filled still must pass every rule.
        let s = input_script(
            r#"{"type":"text_input","title":"t","store_as":"c","required":true,"skippable":true,"exact_match":["blue"],"next":"end"}"#,
        )
        .unwrap();
        let Step::TextInput(t) = &s.steps["ask"] else { panic!() };
        let r = t.rules();
        assert!(r.skippable && r.accepts(""));
        assert!(!r.accepts("green"));
        assert!(r.accepts("blue"));
        assert_eq!(skipped_var_name("colour"), "colour_skipped");

        let s = input_script(
            r#"{"type":"path_picker","title":"t","store_as":"f","target":"file","extensions":".jpg","skippable":true,"must_exist":false,"next":"end"}"#,
        )
        .unwrap();
        let Step::PathPicker(p) = &s.steps["ask"] else { panic!() };
        assert!(p.rules().accepts(""));
        assert!(!p.rules().accepts("/tmp/x.png"));
        assert!(p.rules().accepts("/tmp/x.jpg"));
    }
}

#[cfg(test)]
mod shipped {
    use super::*;

    /// Every script shipped in `data/scripts` must load and validate.
    #[test]
    fn shipped_scripts_are_valid() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/scripts");
        let found = load_dir(&dir, Origin::System);
        let files = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).count();
        assert_eq!(found.len(), files, "a shipped script failed to validate (see warnings)");
        for f in fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")) {
            load_file(&f.path()).unwrap_or_else(|e| panic!("{}: {e}", f.path().display()));
        }
        // The ArtCraft suite ships for Arch plus one apt and one dnf variant
        // per app; only the two Docker setup add-ons are also non-Arch.
        const CRAFT: [&str; 17] = [
            "anicraft",
            "cadcraft",
            "craft-anything",
            "deckcraft",
            "designcraft",
            "effectcraft",
            "figcraft",
            "filmcraft",
            "gridcraft",
            "lightcraft",
            "materialcraft",
            "pdfcraft",
            "photocraft",
            "soundcraft",
            "texturecraft",
            "vectorcraft",
            "wordcraft",
        ];
        // Add-ons that were once Arch-only and now ship an apt and a dnf
        // variant as well.
        const PORTED: [&str; 13] = [
            "cloudflare-warp-gaming",
            "crabdisk",
            "dev-toolchain",
            "flatpak-setup",
            "fonts-pack",
            "gaming-setup",
            "laravel-php",
            "misterdownloadmanager",
            "multimedia-codecs",
            "nazra",
            "paper-desktop",
            "peazip",
            "podman-containers",
        ];

        let mut other: Vec<String> = found
            .iter()
            .filter(|l| !l.script.package_manager.supports(BackendKind::Pacman))
            .map(|l| l.script.id.clone())
            .collect();
        other.sort_unstable();
        let mut expected: Vec<String> = ["docker-setup-apt-id-1", "docker-setup-dnf-id-1"]
            .into_iter()
            .map(str::to_string)
            .collect();
        for repo in CRAFT.iter().chain(PORTED.iter()) {
            expected.push(format!("{repo}-apt-id-1"));
            expected.push(format!("{repo}-dnf-id-1"));
        }
        expected.sort_unstable();
        assert_eq!(other, expected, "an apt/dnf-only add-on is missing or unexpected");

        let ids_for = |kind| {
            found
                .iter()
                .filter(|l| l.script.package_manager.supports(kind))
                .map(|l| l.script.id.as_str())
                .collect::<Vec<_>>()
        };
        let apt = ids_for(BackendKind::Apt);
        let dnf = ids_for(BackendKind::Dnf);
        assert_eq!(
            apt.len(),
            2 + 1 + CRAFT.len() + PORTED.len(),
            "two `any`, Docker, every ArtCraft app and every ported add-on on apt"
        );
        assert_eq!(
            dnf.len(),
            2 + 1 + CRAFT.len() + PORTED.len(),
            "two `any`, Docker, every ArtCraft app and every ported add-on on dnf"
        );

        for repo in CRAFT {
            assert!(found.iter().any(|l| l.script.id == format!("{repo}-id-1")), "{repo}-id-1 is missing");
            for (pm, kind, other_kind) in [
                ("apt", BackendKind::Apt, BackendKind::Dnf),
                ("dnf", BackendKind::Dnf, BackendKind::Apt),
            ] {
                let id = format!("{repo}-{pm}-id-1");
                let l = found.iter().find(|l| l.script.id == id).unwrap_or_else(|| panic!("{id} is missing"));
                assert!(l.script.package_manager.supports(kind), "{id} must support {kind:?}");
                assert!(!l.script.package_manager.supports(other_kind), "{id} must not support {other_kind:?}");
            }
        }
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn signature_is_stable_and_sorted() {
        let a = script_signature();
        let b = script_signature();
        assert_eq!(a, b);
        assert!(a.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn cached_load_matches_a_fresh_load() {
        let fresh: Vec<String> = load_all().into_iter().map(|l| l.script.id).collect();
        let cached: Vec<String> = load_all_cached().into_iter().map(|l| l.script.id).collect();
        let again: Vec<String> = load_all_cached().into_iter().map(|l| l.script.id).collect();
        assert_eq!(fresh, cached);
        assert_eq!(cached, again);
    }
}
