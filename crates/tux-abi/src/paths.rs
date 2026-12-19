//! Where things live. Works from a cargo build tree and from an installed
//! prefix such as `/usr`.
//!
//! The shipped data is organised as:
//!
//! ```text
//! data/
//! ├── scripts/   (shared by every backend — add-on scripts)
//! ├── pacman/    (pacman & libalpm)
//! ├── apt/       (apt/dpkg)
//! └── dnf/       (dnf/rpm)
//! ```
//!
//! [`data_dir`] points at the *default backend's* tree (`data/pacman/`); the
//! apt and dnf trees are its siblings. [`for_backend`] remaps a
//! default-backend path onto the requested backend's tree.

use std::ffi::{c_char, CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const APP_DIR: &str = "tux-store";

/// Directory containing the running executable.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The user's home directory: `$HOME`, else the passwd entry of the current
/// user. (Never a temp directory — caches must land in the user's `~/.cache`.)
pub fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    passwd_home().unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn passwd_home() -> Option<PathBuf> {
    let mut buf = vec![0u8; 4096];
    // SAFETY: all pointers are valid for the duration of the call; `pw_dir`
    // points into `buf`, which outlives the copy made below.
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut res: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(libc::getuid(), &mut pwd, buf.as_mut_ptr().cast::<c_char>(), buf.len(), &mut res);
        if rc != 0 || res.is_null() || pwd.pw_dir.is_null() {
            return None;
        }
        let dir = CStr::from_ptr(pwd.pw_dir).to_bytes();
        (!dir.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(dir)))
    }
}

/// Data trees of the default (pacman) backend: `data/pacman/` in a source
/// checkout or a `$TUX_DATA_DIR` override, `/usr/share/tux-store/pacman/`
/// when installed by `make install`.
///
/// [`data_root`] derives the apt/dnf trees from this: they are siblings of
/// the returned path (`data/apt/`, `data/dnf/`).
pub fn data_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let exe = exe_dir();
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = std::env::var_os("TUX_DATA_DIR") {
            candidates.push(PathBuf::from(p));
        }
        if let Some(m) = std::env::var_os("CARGO_MANIFEST_DIR") {
            let m = PathBuf::from(m);
            candidates.push(m.join("../../data"));
            candidates.push(m.join("data"));
        }
        candidates.push(exe.join("../share").join(APP_DIR));
        candidates.push(exe.join("../../../data"));
        candidates.push(exe.join("../../data"));
        candidates.push(exe.join("data"));
        candidates.push(PathBuf::from("data"));
        // Current layout: per-backend subfolders under one `data/` tree.
        let found = candidates
            .iter()
            .find(|c| c.join("pacman/categories.json").is_file())
            .map(|c| c.join("pacman"));
        found
            .or_else(|| {
                // Fallback for a plain `data/` without a `pacman/` subfolder.
                candidates.iter().find(|c| c.join("categories.json").is_file()).cloned()
            })
            .map(|p| p.canonicalize().unwrap_or(p))
            .unwrap_or_else(|| PathBuf::from("data/pacman"))
    })
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    // The XDG spec says relative values must be ignored.
    match std::env::var_os(var).filter(|p| Path::new(p).is_absolute()) {
        Some(p) => PathBuf::from(p).join(APP_DIR),
        None => home().join(fallback).join(APP_DIR),
    }
}

/// `~/.cache/tux-store` (or `$XDG_CACHE_HOME/tux-store`) — the one place the
/// store caches anything. "Clear cache" wipes this whole directory.
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}

/// `~/.config/tux-store`
pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

/// The shared top-level `data/` tree that [`data_dir`] lives in
/// (e.g. the repository `data/` or `/usr/share/tux-store/`).
///
/// Normally the parent of the default backend's tree — the two are told
/// apart by the shared `scripts/` folder at the top level.
fn data_base_dir() -> PathBuf {
    let d = data_dir();
    if let Some(parent) = d.parent() {
        if parent.join("scripts").is_dir() {
            return parent.to_path_buf();
        }
    }
    d.to_path_buf()
}

/// Scripts shipped with the store (`<data>/scripts/*.json`, root-owned).
/// `data/scripts/` is shared by every backend and stays at the top level.
pub fn system_scripts_dir() -> PathBuf {
    data_base_dir().join("scripts")
}

/// Scripts written by the user (`~/.config/tux-store/scripts/*.json`).
pub fn user_scripts_dir() -> PathBuf {
    config_dir().join("scripts")
}

/// The per-backend data root.
///
/// `data/` itself is the shared root (`data/scripts/` belongs to every
/// backend); each package manager has its own subfolder directly below it:
/// `data/pacman/` (pacman & libalpm), `data/apt/` (apt/dpkg) and
/// `data/dnf/` (dnf/rpm).
pub fn data_root(kind: crate::backend::BackendKind) -> PathBuf {
    let base = data_base_dir();
    match kind {
        crate::backend::BackendKind::Apt => base.join("apt"),
        crate::backend::BackendKind::Dnf => base.join("dnf"),
        _ => data_dir().to_path_buf(),
    }
}

/// Custom add-on categories shipped with the store
/// (`<backend data root>/addon_categories/<id>/<id>.json`). Default backend.
pub fn system_addon_categories_dir() -> PathBuf {
    data_dir().join("addon_categories")
}

/// Custom add-on categories written by the user
/// (`~/.config/tux-store/addon_categories/<id>/<id>.json`).
pub fn user_addon_categories_dir() -> PathBuf {
    config_dir().join("addon_categories")
}

/// Add-on repositories shipped with the store
/// (`<backend data root>/addon-repos/<id>/<id>.json`). Default backend.
pub fn system_addon_repos_dir() -> PathBuf {
    data_dir().join("addon-repos")
}

/// Add-on repositories written by the user
/// (`~/.config/tux-store/addon-repos/<id>/<id>.json`).
pub fn user_addon_repos_dir() -> PathBuf {
    config_dir().join("addon-repos")
}

/// Screenshots shipped with the store (`<backend data root>/screenshots/<package>/…`).
/// Default backend.
pub fn system_screenshots_dir() -> PathBuf {
    data_dir().join("screenshots")
}

/// Screenshots added by the user (`~/.config/tux-store/screenshots/<package>/…`).
pub fn user_screenshots_dir() -> PathBuf {
    config_dir().join("screenshots")
}

/// Remote image links shipped with the store
/// (`<backend data root>/images/remote_images.json`). Default backend.
pub fn system_remote_images_file() -> PathBuf {
    data_dir().join("images/remote_images.json")
}

/// The user's own remote image links (`~/.config/tux-store/remote_images.json`).
pub fn user_remote_images_file() -> PathBuf {
    config_dir().join("remote_images.json")
}

/// Packages to hide: the default backend's shipped list and the user's own
/// list. `for_backend` remaps the shipped list per backend.
pub fn hidden_packages_files() -> Vec<PathBuf> {
    vec![data_dir().join("hidden_packages.json"), config_dir().join("hidden_packages.json")]
}

/// Re-root a default-backend path onto the requested backend's tree.
///
/// `paths::data_dir()` is the pacman data tree, so
/// `data/pacman/hidden_packages.json` becomes
/// `data/apt/hidden_packages.json` (or `data/dnf/…`). Paths outside the
/// default data tree (e.g. the user's config files) are returned unchanged,
/// and pacman/libalpm keep their path as-is.
pub fn for_backend(path: &Path, kind: crate::backend::BackendKind) -> PathBuf {
    if !matches!(kind, crate::backend::BackendKind::Apt | crate::backend::BackendKind::Dnf) {
        return path.to_path_buf();
    }
    let target = data_root(kind);
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let root = data_dir().canonicalize().unwrap_or_else(|_| data_dir().to_path_buf());
    if let Ok(rel) = abs.strip_prefix(&root) {
        return target.join(rel);
    }
    path.to_path_buf()
}

/// Where the log of every add-on install / uninstall is saved:
/// `$XDG_STATE_HOME/tux-store/logs` (default `~/.local/state/tux-store/logs`).
/// Files are named `tux-store-<HH-MM-SS>-<YYYY-MM-DD>-<add-on name>.log`.
pub fn logs_dir() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state").join("logs")
}

/// Exact file name of the detailed diagnostic log.
pub const DETAILED_LOG_FILENAME: &str = "tuxstore_log.txt";

/// Exact full path of the detailed diagnostic log file:
/// `$XDG_STATE_HOME/tux-store/logs/tuxstore_log.txt`
/// (default `~/.local/state/tux-store/logs/tuxstore_log.txt`).
///
/// Opened in append-only mode when "Enable Log" is turned ON in Settings.
pub fn detailed_log_file() -> PathBuf {
    logs_dir().join(DETAILED_LOG_FILENAME)
}

/// Where install records ("receipts") of add-on packages are kept:
/// `$XDG_DATA_HOME/tux-store/addons` (default `~/.local/share/tux-store/addons`).
pub fn addons_state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"));
    base.join(APP_DIR).join("addons")
}

/// Is `name` an executable regular file in `$PATH`?
pub fn in_path(name: &str) -> bool {
    find_in_path(name).is_some()
}

/// Resolve an executable `name` in `$PATH` to its full path.
pub fn find_in_path(name: &str) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| {
        let candidate = dir.join(name);
        candidate
            .metadata()
            .ok()
            .filter(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .map(|_| candidate.to_string_lossy().into_owned())
    })
}

/// Locate the `script` pty wrapper (`util-linux`), preferring standard system
/// locations so `pkexec` can find it regardless of its sanitized `PATH`.
pub fn find_script_binary() -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    for fixed in ["/usr/bin/script", "/bin/script"] {
        if Path::new(fixed)
            .metadata()
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
        {
            return Some(fixed.to_string());
        }
    }
    find_in_path("script")
}
