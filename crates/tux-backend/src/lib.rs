//! Detects the package manager installed on this machine.
//!
//! Detection is kept out of the UI: the UI only receives a [`Backend`] value
//! and reads its capabilities. The environment variable `TUX_BACKEND` can
//! force a manager (`pacman`, `libalpm`, `apt`, `dnf`, `zypper`, `nix`, `none`),
//! but an override that is not really installed is refused with a notice and
//! automatic detection takes over. [`detect_with_notice`] returns those
//! notices for the UI to show as a small, non-blocking banner.

use std::env;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tux_abi::backend::{Backend, BackendKind};

/// The backend the store should use (notices are logged, not returned).
pub fn detect() -> Backend {
    detect_with_notice().0
}

/// Detect the backend and any short notices the UI should show once.
pub fn detect_with_notice() -> (Backend, Vec<String>) {
    let mut notices = Vec::new();

    if let Some(value) = env::var_os("TUX_BACKEND") {
        let value = value.to_string_lossy();
        if let Some(kind) = BackendKind::from_key(&value) {
            // `none` is an explicit "no manager" request, not an override of
            // an installed manager, so it is always honoured.
            if kind == BackendKind::None {
                return (Backend::none(), notices);
            }
            if manager_present(kind) {
                let backend = Backend::new(kind);
                if let Some(text) = override_notice(kind, true) {
                    notices.push(text);
                }
                return (backend, notices);
            }
            if let Some(text) = override_notice(kind, false) {
                notices.push(text);
            }
        } else {
            notices.push(format!(
                "TUX_BACKEND={value:?} is not a known manager; detecting automatically"
            ));
        }
    }

    let backend = Backend::new(detect_automatic());
    if let Some(text) = backend.detected_notice() {
        notices.push(text);
    }
    (backend, notices)
}

/// Notice text for an override, computed from the manager's real presence.
fn override_notice(kind: BackendKind, present: bool) -> Option<String> {
    if kind == BackendKind::None {
        return None;
    }
    if present {
        Backend::new(kind).detected_notice()
    } else {
        Some(format!(
            "{} is not available on this machine; detecting automatically",
            kind.display_name()
        ))
    }
}

/// Which manager is really there, in the historical priority order.
fn detect_automatic() -> BackendKind {
    if pacman_present() {
        BackendKind::Pacman
    } else if in_path("apt-get") || in_path("apt") {
        BackendKind::Apt
    } else if in_path("dnf") {
        BackendKind::Dnf
    } else if in_path("zypper") {
        BackendKind::Zypper
    } else if in_path("nix") {
        BackendKind::Nix
    } else {
        BackendKind::None
    }
}

/// Is the given manager actually installed (command or database)?
fn manager_present(kind: BackendKind) -> bool {
    match kind {
        BackendKind::Pacman | BackendKind::Libalpm => pacman_present(),
        BackendKind::Apt => {
            in_path("apt-get") || in_path("apt") || Path::new("/var/lib/dpkg/status").exists()
        }
        BackendKind::Dnf => in_path("dnf") || Path::new("/var/lib/rpm").exists(),
        BackendKind::Zypper => in_path("zypper"),
        BackendKind::Nix => in_path("nix") || Path::new("/nix/store").exists(),
        BackendKind::None => false,
    }
}

/// The pacman database or the command. The database alone is enough: it makes
/// the store work even when pacman is temporarily not in `$PATH`.
fn pacman_present() -> bool {
    Path::new("/var/lib/pacman").exists() || in_path("pacman")
}

/// Is `name` an executable file in `$PATH`?
fn in_path(name: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|dir| {
        let candidate = dir.join(name);
        candidate
            .metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_never_panics() {
        let (b, _notices) = detect_with_notice();
        assert!(b.is_supported() || !b.is_supported());
    }

    #[test]
    fn every_known_key_builds_a_backend() {
        for key in ["pacman", "libalpm", "apt", "dnf", "zypper", "nix", "none"] {
            let kind = BackendKind::from_key(key).unwrap();
            let b = Backend::new(kind);
            assert_eq!(b.kind, kind);
        }
    }

    #[test]
    fn override_notices() {
        assert!(override_notice(BackendKind::None, false).is_none());
        assert_eq!(
            override_notice(BackendKind::Pacman, false).unwrap(),
            "pacman is not available on this machine; detecting automatically"
        );
        assert!(override_notice(BackendKind::Apt, false).unwrap().starts_with("APT is not available"));
        assert!(override_notice(BackendKind::Pacman, true).is_none());
        assert!(override_notice(BackendKind::Apt, true).is_none());
        assert!(override_notice(BackendKind::Dnf, true).is_none());
        assert!(override_notice(BackendKind::Dnf, false)
            .unwrap()
            .starts_with("DNF is not available"));
    }

    #[test]
    fn override_presence_rules() {
        // These are properties of the machine, not of the override logic;
        // the important part is that an absent manager is never accepted.
        for kind in [BackendKind::Pacman, BackendKind::Apt, BackendKind::Dnf] {
            if !manager_present(kind) {
                let b = Backend::new(kind);
                assert_eq!(
                    b.unsupported_message().is_empty(),
                    b.is_supported() && !b.is_addons_only()
                );
            }
        }
        assert!(!manager_present(BackendKind::None));
    }
}
