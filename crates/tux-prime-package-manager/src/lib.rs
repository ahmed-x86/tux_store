//! `tux-prime-package-manager` — the single unified middle layer between
//! Tux Store's application/bus crates (`tux-ui`, `tux-search`, `tux-install`,
//! `tux-store`, `tux-script`, `tux-thumbnail`) and every concrete package
//! backend (`tux-pacman`, `tux-libalpm`, `tux-dnf`, `tux-apt`).
//!
//! Responsibilities:
//! 1. Re-export the [`PackageEngine`] trait and shared DTOs from `tux_abi::package_engine`.
//! 2. Detect at runtime which package manager is available on the host (with
//!    `TUX_BACKEND` as a validated manual override fallback).
//! 3. Construct the matching `Box<dyn PackageEngine>` so no caller outside this
//!    crate ever imports or branches on concrete backend crates.

#[cfg(not(any(
    feature = "pacman",
    feature = "apt",
    feature = "dnf",
    feature = "addons-only"
)))]
compile_error!(
    "tux-prime-package-manager: no package backend selected. Enable at least one of the \
     features `pacman`, `apt`, `dnf` (or `addons-only` on purpose); `./build.sh --help` \
     lists the options."
);

pub use tux_abi::package_engine::*;

mod addon_repos_engine;
pub use addon_repos_engine::AddonReposEngine;

mod registry;
pub use registry::{
    build_alternative_engine, engine_registry, family_engine_options, group_options,
    second_package_manager_infos, second_package_manager_registry, switcher_visible, EngineEntry,
};

use std::collections::HashSet;
use std::env;
use std::path::Path;
use tux_abi::backend::{Backend, BackendKind};
use tux_abi::paths::in_path;
use tux_abi::{
    Capabilities, DowngradeEntry, Package, PackageDetails, RemoveMode, Taxonomy, TaxonomyEntry,
    TaxonomyKind, UpdateEntry,
};

/// Engine implementation for recognised-but-unimplemented managers (`zypper`,
/// `nix`) and `BackendKind::None`. Package operations are no-ops; standalone
/// add-on scripts are still served by `tux-search`'s catalog when `addons` is set.
#[derive(Debug, Clone, Copy)]
pub struct AddonsOnlyEngine {
    kind: BackendKind,
    capabilities: Capabilities,
}

impl AddonsOnlyEngine {
    pub fn new(kind: BackendKind) -> Self {
        let capabilities = match kind {
            BackendKind::Zypper | BackendKind::Nix => Capabilities::ADDONS_ONLY,
            _ => Capabilities::NONE,
        };
        Self { kind, capabilities }
    }

    fn unsupported_handle(&self, emit: &TxEmitter) -> OperationHandle {
        emit_output(
            emit,
            format!(
                "{} does not support package transactions.\n",
                self.kind.display_name()
            ),
        );
        OperationHandle::finished(-1)
    }
}

impl PackageEngine for AddonsOnlyEngine {
    fn kind(&self) -> BackendKind {
        self.kind
    }

    fn is_available_on_this_system(&self) -> bool {
        match self.kind {
            BackendKind::Zypper => in_path("zypper"),
            BackendKind::Nix => in_path("nix") || Path::new("/nix/store").exists(),
            _ => false,
        }
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn available_engines(&self) -> Vec<EngineOption> {
        if self.kind == BackendKind::None {
            Vec::new()
        } else {
            vec![EngineOption {
                id: self.kind.key().into(),
                label: self.kind.display_name().into(),
                description: "Add-ons only (package transactions are not supported yet).".into(),
                ..Default::default()
            }]
        }
    }

    fn active_engine_id(&self) -> String {
        self.kind.key().into()
    }

    fn ui_metadata(&self) -> BackendUiMeta {
        BackendUiMeta {
            console_title: format!("{} output", self.kind.display_name()),
            taxonomy_source_labels: TaxonomySourceLabels {
                categories: "from AppStream".into(),
                groups: format!("from {}", self.kind.display_name()),
                repositories: format!("from {}", self.kind.display_name()),
            },
            no_plan_message: format!(
                "{} does not support package install plans yet.",
                self.kind.display_name()
            ),
            meta_remove_hint: "Removing the meta package alone leaves its members installed."
                .into(),
            local_pkg_extensions: Vec::new(),
            required_modules_hint: "Add-ons only: libtux_script.so is enough".into(),
        }
    }

    fn package_url(&self, _repo: &str, _name: &str) -> String {
        String::new()
    }

    fn search(&self, _query: &str) -> Vec<Package> {
        Vec::new()
    }

    fn packages_by_name(&self, _names: &[String]) -> Vec<Package> {
        Vec::new()
    }

    fn exact(&self, _name: &str) -> Package {
        Package::default()
    }

    fn details(&self, _name: &str) -> PackageDetails {
        PackageDetails::default()
    }

    fn local_package(&self, _path: &str) -> Result<LocalPackageInfo, String> {
        Err(format!(
            "{} does not support local package files",
            self.kind.display_name()
        ))
    }

    fn is_valid_local_package(&self, _path: &Path) -> bool {
        false
    }

    fn installed_list(&self) -> Vec<Package> {
        Vec::new()
    }

    fn installed_names(&self) -> HashSet<String> {
        HashSet::new()
    }

    fn updates(&self) -> Result<Vec<UpdateEntry>, String> {
        Ok(Vec::new())
    }

    fn downgrade_check(&self) -> Result<Vec<DowngradeEntry>, String> {
        Ok(Vec::new())
    }

    fn repositories(&self) -> Vec<TaxonomyEntry> {
        Vec::new()
    }

    fn groups(&self) -> Vec<TaxonomyEntry> {
        Vec::new()
    }

    fn taxonomy(&self) -> Taxonomy {
        Taxonomy::default()
    }

    fn taxonomy_section(&self, _kind: TaxonomyKind) -> Vec<TaxonomyEntry> {
        Vec::new()
    }

    fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages {
        TaxonomyPackages {
            kind,
            id: id.to_string(),
            title: id.to_string(),
            subtitle: String::new(),
            packages: Vec::new(),
        }
    }

    fn install(&self, _name: &str, _weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.unsupported_handle(&emit)
    }

    fn install_file(&self, _path: &str, _weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.unsupported_handle(&emit)
    }

    fn remove(&self, _name: &str, _mode: RemoveMode, emit: TxEmitter) -> OperationHandle {
        self.unsupported_handle(&emit)
    }

    fn system_upgrade(&self, emit: TxEmitter) -> OperationHandle {
        self.unsupported_handle(&emit)
    }

    fn system_downgrade(&self, emit: TxEmitter) -> OperationHandle {
        self.unsupported_handle(&emit)
    }

    fn downgrade(&self, _packages: &[String], emit: TxEmitter) -> OperationHandle {
        self.unsupported_handle(&emit)
    }
}

/// Privileged-helper flag handled by the host (`tux-store --engine-transaction JSON`).
pub const HELPER_FLAG: &str = "--engine-transaction";

/// Run the privileged libalpm helper the host was started as. Returns the
/// process exit code. Builds without the `libalpm` feature report that the
/// engine is unavailable.
pub fn run_privileged_helper(json: &str) -> i32 {
    #[cfg(feature = "pacman")]
    {
        tux_libalpm::run_helper(json)
    }
    #[cfg(not(feature = "pacman"))]
    {
        let _ = json;
        eprintln!("tux-store: the libalpm engine is not available in this build");
        2
    }
}

/// Was the adapter for `kind` compiled into this build? `Libalpm` is only
/// `true` when the in-process libalpm engine itself is compiled in.
pub fn compiled_in(kind: BackendKind) -> bool {
    match kind {
        BackendKind::Pacman => cfg!(feature = "pacman"),
        BackendKind::Libalpm => cfg!(feature = "libalpm"),
        BackendKind::Apt => cfg!(feature = "apt"),
        BackendKind::Dnf => cfg!(feature = "dnf"),
        BackendKind::Zypper | BackendKind::Nix | BackendKind::None => true,
    }
}

/// The backends compiled into this build, as `BackendKind::key()` strings.
pub fn compiled_backends() -> Vec<&'static str> {
    [BackendKind::Pacman, BackendKind::Libalpm, BackendKind::Apt, BackendKind::Dnf]
        .into_iter()
        .filter(|k| compiled_in(*k))
        .map(|k| k.key())
        .collect()
}

/// Construct the concrete [`PackageEngine`] for `kind`.
///
/// This is the single place outside the backend crates themselves that maps a
/// detected [`BackendKind`] to its concrete engine implementation.
pub fn build_engine(kind: BackendKind) -> Box<dyn PackageEngine> {
    Box::new(AddonReposEngine::new(build_backend_engine(kind)))
}

/// The concrete backend engine for `kind`, before the add-on repositories are
/// layered on top (see [`AddonReposEngine`]).
fn build_backend_engine(kind: BackendKind) -> Box<dyn PackageEngine> {
    match kind {
        #[cfg(feature = "pacman")]
        BackendKind::Pacman => Box::new(tux_libalpm::ArchEngine::new()),
        #[cfg(feature = "pacman")]
        BackendKind::Libalpm => {
            let engine = tux_libalpm::ArchEngine::new();
            let _ = engine.set_sub_engine(tux_abi::Engine::Libalpm);
            Box::new(engine)
        }
        #[cfg(feature = "apt")]
        BackendKind::Apt => Box::new(tux_apt::AptEngine::new()),
        #[cfg(feature = "dnf")]
        BackendKind::Dnf => Box::new(tux_dnf::DnfEngine::new()),
        BackendKind::Zypper | BackendKind::Nix | BackendKind::None => {
            Box::new(AddonsOnlyEngine::new(kind))
        }
        // The adapter for this manager was left out of the build: behave
        // like a machine without a supported manager (add-ons only).
        #[allow(unreachable_patterns)]
        _ => Box::new(AddonsOnlyEngine::new(BackendKind::None)),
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

/// [`detect`], computed once per process and reused. For code that asks on
/// every request (thumbnails, scripts): re-running detection probes `PATH`
/// each time, and the answer cannot change while the program runs. Anything
/// that must honour a changed `TUX_BACKEND` (tests, startup) uses [`detect`].
pub fn detect_cached() -> Backend {
    static CACHE: std::sync::OnceLock<Backend> = std::sync::OnceLock::new();
    CACHE.get_or_init(detect).clone()
}

/// Detect the backend metadata and any short notices the UI should show once.
pub fn detect_with_notice() -> (Backend, Vec<String>) {
    let mut notices = Vec::new();

    if let Some(value) = env::var_os("TUX_BACKEND") {
        let value = value.to_string_lossy();
        if let Some(kind) = BackendKind::from_key(&value) {
            if kind == BackendKind::None {
                return (Backend::none(), notices);
            }
            if !compiled_in(kind) && kind != BackendKind::Libalpm {
                notices.push(format!(
                    "{} support is not compiled into this build; detecting automatically",
                    kind.display_name()
                ));
            } else if manager_present(kind) {
                let backend = Backend::new(kind);
                if let Some(text) = override_notice(kind, true) {
                    notices.push(text);
                }
                return (backend, notices);
            } else if let Some(text) = override_notice(kind, false) {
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

/// Probe registered backends in priority order using each backend's own
/// [`PackageEngine::is_available_on_this_system`] check.
fn detect_automatic() -> BackendKind {
    for kind in [
        BackendKind::Pacman,
        BackendKind::Apt,
        BackendKind::Dnf,
        BackendKind::Zypper,
        BackendKind::Nix,
    ] {
        if manager_present(kind) {
            return kind;
        }
    }
    BackendKind::None
}

/// Is the given manager actually installed on the host?
pub fn manager_present(kind: BackendKind) -> bool {
    match kind {
        #[cfg(feature = "pacman")]
        BackendKind::Pacman | BackendKind::Libalpm => {
            tux_pacman::PacmanEngine::new().is_available_on_this_system()
        }
        #[cfg(feature = "apt")]
        BackendKind::Apt => tux_apt::AptEngine::new().is_available_on_this_system(),
        #[cfg(feature = "dnf")]
        BackendKind::Dnf => tux_dnf::DnfEngine::new().is_available_on_this_system(),
        BackendKind::Zypper | BackendKind::Nix => {
            AddonsOnlyEngine::new(kind).is_available_on_this_system()
        }
        BackendKind::None => false,
        // Not compiled into this build: never reported as present.
        #[allow(unreachable_patterns)]
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tux_abi::Operation;

    #[test]
    fn operation_handle_waits_for_finished_and_spawned() {
        assert_eq!(OperationHandle::finished(0).wait(), 0);
        assert_eq!(OperationHandle::finished(42).wait(), 42);
        let handle = OperationHandle::spawned(std::thread::spawn(|| 7));
        assert_eq!(handle.wait(), 7);
    }

    #[test]
    fn addons_only_engine_is_object_safe_and_exposes_expected_capabilities() {
        let zypper: Arc<dyn PackageEngine> = Arc::new(AddonsOnlyEngine::new(BackendKind::Zypper));
        assert_eq!(zypper.kind(), BackendKind::Zypper);
        assert_eq!(zypper.capabilities(), Capabilities::ADDONS_ONLY);
        assert!(zypper.search("vlc").is_empty());
        assert!(!zypper.is_valid_local_package(Path::new("/tmp/foo.rpm")));

        let none: Box<dyn PackageEngine> = Box::new(AddonsOnlyEngine::new(BackendKind::None));
        assert_eq!(none.kind(), BackendKind::None);
        assert_eq!(none.capabilities(), Capabilities::NONE);

        let captured: Arc<Mutex<Vec<String>>> = Arc::default();
        let out = captured.clone();
        let emit: TxEmitter = Arc::new(move |ev| {
            if let TxEvent::Output(s) = ev {
                out.lock().unwrap().push(s);
            }
        });
        assert_eq!(
            none.run_operation(
                &Operation::Install {
                    name: "vlc".into()
                },
                &Weights::new(),
                emit
            )
            .wait(),
            -1
        );
        assert_eq!(captured.lock().unwrap().len(), 1);
    }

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
            if kind == BackendKind::Libalpm && !cfg!(feature = "libalpm") {
                // Without the libalpm engine the Arch engine runs Direct.
                if cfg!(feature = "pacman") {
                    assert_eq!(engine.kind(), BackendKind::Pacman);
                } else {
                    assert_eq!(engine.kind(), BackendKind::None);
                }
            } else if compiled_in(kind) {
                assert_eq!(engine.capabilities(), b.capabilities);
                assert_eq!(engine.kind(), kind);
            } else {
                // Left out of this build: add-ons only, never a broken engine.
                assert_eq!(engine.kind(), BackendKind::None);
                assert_eq!(engine.capabilities(), Capabilities::NONE);
            }
        }
    }

    #[test]
    fn compiled_backends_matches_features() {
        let list = compiled_backends();
        assert_eq!(list.contains(&"pacman"), cfg!(feature = "pacman"));
        assert_eq!(list.contains(&"libalpm"), cfg!(feature = "libalpm"));
        assert_eq!(list.contains(&"apt"), cfg!(feature = "apt"));
        assert_eq!(list.contains(&"dnf"), cfg!(feature = "dnf"));
    }

    #[test]
    fn excluded_backend_is_never_detected_as_present() {
        for kind in [BackendKind::Pacman, BackendKind::Apt, BackendKind::Dnf] {
            if !compiled_in(kind) {
                assert!(!manager_present(kind), "{kind:?} is not compiled in");
            }
        }
    }

    #[test]
    fn non_arch_engines_never_expose_direct_pacman_option() {
        for kind in [BackendKind::Dnf, BackendKind::Apt] {
            if !compiled_in(kind) {
                continue;
            }
            let engine = build_engine(kind);
            let options = engine.available_engines();
            assert_eq!(options.len(), 1);
            assert!(!options[0].label.to_lowercase().contains("pacman"));
            assert_ne!(engine.active_engine_id(), "direct");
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
