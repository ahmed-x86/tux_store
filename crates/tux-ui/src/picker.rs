//! The native file/folder dialog behind a script's `path_picker` icon.
//!
//! The store has no toolkit file dialog of its own, so — like `xdg-open` for
//! links — this asks the desktop: `zenity --file-selection` first, then
//! `kdialog`. Both respect the folder-vs-file choice and, where they can, the
//! extension allow list. An *exclude* list cannot be expressed in either, so
//! the dialog then opens unfiltered and the picked path is judged by the same
//! [`InputRules`] validation as a typed one (see `tux_abi::script`).
//!
//! [`pick_blocking`] blocks until the user answers; callers run it on their
//! own thread and hop back to the UI thread with the result.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use tux_abi::paths;
use tux_abi::script::{InputKind, InputRules};

/// What the dialog came back with.
pub enum Pick {
    Path(String),
    /// The user closed the dialog without choosing.
    Cancelled,
    /// No dialog program is installed; the message is shown in the dialog.
    Unavailable(String),
}

/// `~/…` expanded, everything else as-is (the stored value stays as typed).
fn expand_home(v: &str) -> PathBuf {
    if let Some(rest) = v.strip_prefix("~/") {
        paths::home().join(rest)
    } else if v == "~" {
        paths::home()
    } else {
        PathBuf::from(v)
    }
}

/// The folder the dialog should open in: the typed path when it is a folder,
/// its parent when it names a file, else the home directory.
fn start_dir(current: &str, target_folder: bool) -> PathBuf {
    let p = expand_home(current.trim());
    if p.is_dir() {
        return p;
    }
    if !target_folder {
        if let Some(parent) = p.parent() {
            if parent.is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    paths::home()
}

/// The restrictive allow list as glob patterns (`*.jpg`), or empty when every
/// extension is accepted (`"*"`/omitted — including the exclude-only form,
/// which no dialog can express).
fn allow_patterns(rules: &InputRules) -> Vec<String> {
    if rules.allow_extensions.is_empty() || rules.allow_extensions.iter().any(|e| e == "*") {
        return Vec::new();
    }
    rules
        .allow_extensions
        .iter()
        .map(|e| format!("*{e}"))
        .collect()
}

fn run(program: &str, args: &[String]) -> Pick {
    match Command::new(program).args(args).stdin(Stdio::null()).output() {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            match text.trim().lines().next().map(str::trim).filter(|l| !l.is_empty()) {
                Some(p) => Pick::Path(p.to_string()),
                None => Pick::Cancelled,
            }
        }
        Ok(out) => {
            // Zenity/kdialog exit 1 on cancel (and print nothing).
            let why = String::from_utf8_lossy(&out.stderr);
            let why = why.trim();
            if !why.is_empty() {
                log::warn!("{program} file dialog: {why}");
            }
            Pick::Cancelled
        }
        Err(e) => {
            log::warn!("cannot run {program}: {e}");
            Pick::Cancelled
        }
    }
}

fn zenity(rules: &InputRules, title: &str, current: &str) -> Pick {
    let folder = rules.kind == InputKind::Path && rules.target_folder;
    let mut args = vec!["--file-selection".to_string(), format!("--title={title}")];
    if folder {
        args.push("--directory".into());
        args.push(format!("--filename={}", start_dir(current, true).display()));
    } else {
        let patterns = allow_patterns(rules);
        if !patterns.is_empty() {
            args.push(format!("--file-filter={}", format!("Files | {}", patterns.join(" "))));
        }
        let start = if current.trim().is_empty() {
            start_dir(current, false)
        } else {
            expand_home(current.trim())
        };
        args.push(format!("--filename={}", start.display()));
    }
    run("zenity", &args)
}

fn kdialog(rules: &InputRules, title: &str, current: &str) -> Pick {
    let folder = rules.kind == InputKind::Path && rules.target_folder;
    let mut args = vec![format!("--title={title}")];
    if folder {
        args.push("--getexistingdirectory".into());
        args.push(start_dir(current, true).to_string_lossy().into_owned());
    } else {
        args.push("--getopenfilename".into());
        let start = if current.trim().is_empty() {
            start_dir(current, false)
        } else {
            expand_home(current.trim())
        };
        args.push(start.to_string_lossy().into_owned());
        let patterns = allow_patterns(rules);
        if !patterns.is_empty() {
            args.push(format!("{}|Files", patterns.join(" ")));
        }
    }
    run("kdialog", &args)
}

/// Open the desktop's dialog and wait for the answer. `title` is the step's
/// title; `current` is what is already in the text box.
pub fn pick_blocking(rules: &InputRules, title: &str, current: &str) -> Pick {
    let title = if title.trim().is_empty() { "Choose a path" } else { title };
    if paths::in_path("zenity") {
        return zenity(rules, title, current);
    }
    if paths::in_path("kdialog") {
        return kdialog(rules, title, current);
    }
    Pick::Unavailable(
        "No file picker is installed (zenity or kdialog). Type the path instead.".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(target_folder: bool, allow: &[&str]) -> InputRules {
        InputRules {
            kind: InputKind::Path,
            target_folder,
            allow_extensions: allow.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn patterns_only_for_a_restrictive_allow_list() {
        assert!(allow_patterns(&rules(false, &["*"])).is_empty());
        assert!(allow_patterns(&rules(false, &[])).is_empty());
        assert_eq!(allow_patterns(&rules(false, &[".jpg", ".png"])), ["*.jpg", "*.png"]);
    }

    #[test]
    fn start_dir_falls_back_home() {
        let home = paths::home();
        assert_eq!(start_dir("", true), home);
        assert_eq!(start_dir("/definitely/not/here", false), home);
        assert_eq!(start_dir(&home.to_string_lossy(), true), home);
    }
}
