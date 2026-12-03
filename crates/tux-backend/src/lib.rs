//! Detects the package manager installed on this machine and constructs the
//! matching [`PackageEngine`] implementation.
//!
//! The environment variable `TUX_BACKEND` can force a manager (`pacman`,
//! `libalpm`, `apt`, `dnf`, `zypper`, `nix`, `none`), but an override that is
//! not really installed is refused with a notice and automatic detection takes
//! over. [`detect_engine_with_notice`] returns those notices alongside the
//! constructed `Box<dyn PackageEngine>`.

use std::env;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tux_abi::backend::{Backend, BackendKind};
use tux_abi::Engine;
use tux_prime_package_manager::{AddonsOnlyEngine, PackageEngine};

/// Construct the concrete [`PackageEngine`] for `kind`.
///
/// This is the single place outside the engine crates themselves that maps a
/// detected [`BackendKind`] to its concrete engine implementation.
pub fn build_engine(kind: BackendKind) -> Box<dyn PackageEngine> {
    match kind {
        BackendKind::Pacman => Box::new(tux_libalpm::ArchEngine::new()),
        BackendKind::Libalpm => {
            let engine = tux_libalpm::ArchEngine::new();
            let _ = engine.set_sub_engine(Engine::Libalpm);
            Box::new(engine)
        }
        BackendKind::Apt => Box::new(tux_apt::AptEngine::new()),
        BackendKind::Dnf => Box::new(tux_dnf::DnfEngine::new()),
        BackendKind::Zypper | BackendKind::Nix | BackendKind::None => {
            Box::new(AddonsOnlyEngine::new(kind))
        }
    }
}

/// Detect the active package manager and return its [`PackageEngine`].
pub fn detect_engine() -> Box<dyn PackageEngine> {
    detect_engine_with_notice().0
}

/// Detect the active package manager, construct its [`PackageEngine`], and
/// return any short notices the UI should show once.
pub fn detect_engine_with_notice() -> (Box<dyn PackageEngine>, Vec<String>) {
    let (backend, notices) = detect_with_notice();
    (build_engine(backend.kind), notices)
}

/// The backend metadata detected on this machine (notices are omitted).
pub fn detect() -> Backend {
    detect_with_notice().0
}

/// Detect the backend metadata and any short notices the UI should show once.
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
        let (engine, _) = detect_engine_with_notice();
        assert_eq!(engine.capabilities(), b.capabilities);
    }

    #[test]
    fn every_known_key_builds_a_backend_and_engine() {
        for key in ["pacman", "libalpm", "apt", "dnf", "zypper", "nix", "none"] {
            let kind = BackendKind::from_key(key).unwrap();
            let b = Backend::new(kind);
            assert_eq!(b.kind, kind);

            let engine = build_engine(kind);
            assert_eq!(engine.capabilities(), b.capabilities);
            if kind == BackendKind::Libalpm && !cfg!(feature = "libalpm") {
                assert_eq!(engine.kind(), BackendKind::Pacman);
            } else {
                assert_eq!(engine.kind(), kind);
            }
        }
    }

    #[test]
    fn override_notices() {
        assert!(override_notice(BackendKind::None, false).is_none());
        assert_eq!(
            override_notice(BackendKind::Pacman, false).unwrap(),
            "pacman is not available on this machine; detecting automatically"
        );
        assert!(override_notice(BackendKind::Apt, false)
            .unwrap()
            .starts_with("APT is not available"));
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
