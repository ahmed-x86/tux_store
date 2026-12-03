//! `tux-prime-package-manager` — the single trait boundary between Tux Store's
//! bus modules (`tux-search`, `tux-install`) and every concrete package-manager
//! adapter (`tux-pacman`, `tux-libalpm`, `tux-apt`, `tux-dnf`).
//!
//! Progress-line parsing, error classification, and command construction stay
//! strictly private inside each engine crate.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use tux_abi::{
    BackendKind, Capabilities, DowngradeEntry, Engine, Operation, Package, PackageDetails,
    RemoveMode, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};

/// Package name -> installed size (bytes) used by engines that weight download
/// progress by known package sizes.
pub type Weights = HashMap<String, u64>;

/// One event streamed from a running privileged transaction.
#[derive(Debug, Clone)]
pub enum TxEvent {
    Output(String),
    Progress(f64),
}

/// Thread-safe callback sink for transaction output and progress.
pub type TxEmitter = Arc<dyn Fn(TxEvent) + Send + Sync>;

/// Emit a raw output chunk through `emit`.
pub fn emit_output(emit: &TxEmitter, text: impl Into<String>) {
    emit(TxEvent::Output(text.into()));
}

/// Emit a clamped `0.0..=1.0` progress fraction through `emit`.
pub fn emit_progress(emit: &TxEmitter, fraction: f64) {
    emit(TxEvent::Progress(fraction.clamp(0.0, 1.0)));
}

/// Handle to a running (or immediately completed) package transaction.
pub struct OperationHandle {
    join: Option<JoinHandle<i32>>,
    immediate: i32,
}

impl OperationHandle {
    /// Wrap a background worker thread returning the process/transaction exit code.
    pub fn spawned(join: JoinHandle<i32>) -> Self {
        Self {
            join: Some(join),
            immediate: -1,
        }
    }

    /// Return an already-resolved handle (e.g. validation failure or unsupported backend).
    pub fn finished(exit_code: i32) -> Self {
        Self {
            join: None,
            immediate: exit_code,
        }
    }

    /// Block until the operation finishes and return its exit code (`0` on success).
    pub fn wait(self) -> i32 {
        match self.join {
            Some(handle) => handle.join().unwrap_or(-1),
            None => self.immediate,
        }
    }
}

/// Read-only inspection result for a local package archive (`.pkg.tar.*`, `.deb`, `.rpm`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalPackageInfo {
    pub package: Package,
    pub details: PackageDetails,
    pub reinstall: bool,
}

/// Resolved package list for one taxonomy section entry (category, group, or repository).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxonomyPackages {
    pub kind: TaxonomyKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub packages: Vec<Package>,
}

impl Default for TaxonomyPackages {
    fn default() -> Self {
        Self {
            kind: TaxonomyKind::Category,
            id: String::new(),
            title: String::new(),
            subtitle: String::new(),
            packages: Vec::new(),
        }
    }
}

/// The single package-manager interface that `tux-search` and `tux-install`
/// are allowed to call.
///
/// Each backend (`tux-pacman` / `tux-libalpm`, `tux-apt`, `tux-dnf`) implements
/// this trait with its own command construction, output parsing, progress
/// tracking, and error handling kept private inside its crate.
pub trait PackageEngine: Send + Sync {
    // ── Identity & capabilities ──

    fn kind(&self) -> BackendKind;
    fn capabilities(&self) -> Capabilities;

    /// Switch sub-engine when supported (e.g. `Direct` <-> `Libalpm` on Arch).
    /// Returns an optional user-facing notice when the requested sub-engine is
    /// unavailable; no-op returning `None` on backends without sub-engines.
    fn set_sub_engine(&self, _engine: Engine) -> Option<String> {
        None
    }

    /// Drop any engine-internal caches (for example cached taxonomy indexes).
    fn invalidate_caches(&self) {}

    // ── Read-only queries ──

    fn search(&self, query: &str) -> Vec<Package>;
    fn packages_by_name(&self, names: &[String]) -> Vec<Package>;
    fn exact(&self, name: &str) -> Package;
    fn details(&self, name: &str) -> PackageDetails;
    fn local_package(&self, path: &str) -> Result<LocalPackageInfo, String>;
    fn is_valid_local_package(&self, path: &Path) -> bool;

    fn installed_list(&self) -> Vec<Package>;
    fn installed_names(&self) -> HashSet<String>;
    fn updates(&self) -> Result<Vec<UpdateEntry>, String>;
    fn downgrade_check(&self) -> Result<Vec<DowngradeEntry>, String>;

    // ── Taxonomy (repositories, groups, AppStream categories) ──

    fn repositories(&self) -> Vec<TaxonomyEntry>;
    fn groups(&self) -> Vec<TaxonomyEntry>;
    fn taxonomy(&self) -> Taxonomy;
    fn taxonomy_section(&self, kind: TaxonomyKind) -> Vec<TaxonomyEntry>;
    fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages;

    // ── Transactions ──

    fn install(&self, name: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle;
    fn install_file(&self, path: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle;
    fn remove(&self, name: &str, mode: RemoveMode, emit: TxEmitter) -> OperationHandle;
    fn system_upgrade(&self, emit: TxEmitter) -> OperationHandle;
    fn system_downgrade(&self, emit: TxEmitter) -> OperationHandle;
    fn downgrade(&self, packages: &[String], emit: TxEmitter) -> OperationHandle;

    /// Dispatch a bus [`Operation`] to the matching typed transaction method.
    fn run_operation(&self, op: &Operation, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        match op {
            Operation::Install { name } => self.install(name, weights, emit),
            Operation::InstallFile { path } => self.install_file(path, weights, emit),
            Operation::Remove { name, mode } => self.remove(name, *mode, emit),
            Operation::SystemUpgrade => self.system_upgrade(emit),
            Operation::SystemDowngrade => self.system_downgrade(emit),
            Operation::Downgrade { packages } => self.downgrade(packages, emit),
        }
    }
}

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

    fn capabilities(&self) -> Capabilities {
        self.capabilities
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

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
}
