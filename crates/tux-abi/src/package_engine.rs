//! Shared `PackageEngine` trait boundary and backend-agnostic DTOs.
//!
//! `tux-prime-package-manager` re-exports everything in this module alongside
//! runtime backend detection and construction, so bus modules (`tux-search`,
//! `tux-install`, `tux-ui`, `tux-store`, …) only depend on
//! `tux-prime-package-manager` and `tux-abi`.

use crate::{
    BackendKind, Capabilities, DowngradeEntry, Engine, Operation, Package, PackageDetails,
    RemoveMode, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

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

/// Handle allowing an owner to cancel a running operation without holding [`OperationHandle`].
#[derive(Clone, Default)]
pub struct CancelHandle {
    inner: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl CancelHandle {
    /// Request cancellation of the associated operation (no-op if unsupported).
    pub fn cancel(&self) {
        if let Some(f) = &self.inner {
            f();
        }
    }

    /// True if this operation supports cancellation.
    pub fn is_supported(&self) -> bool {
        self.inner.is_some()
    }
}

/// Handle to a running (or immediately completed) package transaction.
pub struct OperationHandle {
    join: Option<JoinHandle<i32>>,
    immediate: i32,
    cancel_fn: Option<Arc<dyn Fn() + Send + Sync>>,
    second_error: Option<Arc<std::sync::Mutex<Option<crate::second_package_manager::SecondManagerError>>>>,
}

impl OperationHandle {
    /// Wrap a background worker thread returning the process/transaction exit code.
    pub fn spawned(join: JoinHandle<i32>) -> Self {
        Self {
            join: Some(join),
            immediate: -1,
            cancel_fn: None,
            second_error: None,
        }
    }

    /// Wrap a background worker thread with an explicit cancellation hook.
    pub fn cancellable(
        join: JoinHandle<i32>,
        cancel_fn: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            join: Some(join),
            immediate: -1,
            cancel_fn: Some(cancel_fn),
            second_error: None,
        }
    }

    /// Return an already-resolved handle (e.g. validation failure or unsupported backend).
    pub fn finished(exit_code: i32) -> Self {
        Self {
            join: None,
            immediate: exit_code,
            cancel_fn: None,
            second_error: None,
        }
    }

    /// Attach a shared error slot for secondary package managers.
    pub fn attach_second_error(
        &mut self,
        slot: Arc<std::sync::Mutex<Option<crate::second_package_manager::SecondManagerError>>>,
    ) {
        self.second_error = Some(slot);
    }

    /// Store an immediate secondary-manager error on a finished handle.
    pub fn set_second_error(&mut self, err: crate::second_package_manager::SecondManagerError) {
        self.second_error = Some(Arc::new(std::sync::Mutex::new(Some(err))));
    }

    /// Obtain a cloneable handle that can request cancellation while another thread waits.
    pub fn cancel_handle(&self) -> CancelHandle {
        CancelHandle {
            inner: self.cancel_fn.clone(),
        }
    }

    /// Request cancellation (default no-op for non-cancellable engines).
    pub fn cancel(&self) {
        if let Some(f) = &self.cancel_fn {
            f();
        }
    }

    /// Block until the operation finishes and return its exit code (`0` on success).
    pub fn wait(self) -> i32 {
        match self.join {
            Some(handle) => handle.join().unwrap_or(-1),
            None => self.immediate,
        }
    }

    /// Block until the operation finishes and return `(exit_code, optional_second_error)`.
    pub fn wait_result(self) -> (i32, Option<crate::second_package_manager::SecondManagerError>) {
        let slot = self.second_error.clone();
        let code = self.wait();
        let err = slot.and_then(|s| crate::sync::lock(&s).take());
        (code, err)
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

/// One selectable package-engine choice for Settings > Package Engine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineOption {
    pub id: String,
    pub label: String,
    pub description: String,
    /// Ecosystem family this engine serves (see [`family`]): engines of the
    /// same family are alternatives for each other and are grouped under one
    /// Settings switcher. Empty = unspecified (treated as its own group).
    pub family: String,
}

/// Ecosystem family ids used in [`EngineOption::family`]. A family is the
/// *package format* an engine understands, not the program it runs: `apt` and
/// a PackageKit-on-Debian engine are both `deb`, so the catalogs, scripts and
/// hidden lists keyed by [`crate::BackendKind`] keep working for either.
pub mod family {
    /// pacman packages (`.pkg.tar.*`): Arch and derivatives.
    pub const ARCH: &str = "arch";
    /// Debian packages: Debian, Ubuntu and derivatives.
    pub const DEB: &str = "deb";
    /// RPM packages: Fedora, RHEL and derivatives.
    pub const RPM: &str = "rpm";

    /// The family a [`crate::BackendKind`] belongs to ("" when it has none).
    pub fn of(kind: crate::BackendKind) -> &'static str {
        use crate::BackendKind as K;
        match kind {
            K::Pacman | K::Libalpm => ARCH,
            K::Apt => DEB,
            K::Dnf => RPM,
            K::Zypper | K::Nix | K::None => "",
        }
    }
}

/// Backend-supplied source descriptions shown in Browse section headers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaxonomySourceLabels {
    pub categories: String,
    pub groups: String,
    pub repositories: String,
}

/// Backend-supplied presentation metadata so UI code never hardcodes distro/manager strings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackendUiMeta {
    pub console_title: String,
    pub taxonomy_source_labels: TaxonomySourceLabels,
    pub no_plan_message: String,
    pub meta_remove_hint: String,
    pub local_pkg_extensions: Vec<String>,
    pub required_modules_hint: String,
}

/// The single package-manager interface exposed to all non-backend crates.
///
/// Each backend (`tux-pacman`, `tux-libalpm`, `tux-apt`, `tux-dnf`) implements
/// this trait with its own command construction, output parsing, progress
/// tracking, and error handling kept private inside its crate.
pub trait PackageEngine: Send + Sync {
    // ── Identity, availability & settings ──

    fn kind(&self) -> BackendKind;

    fn display_name(&self) -> &'static str {
        self.kind().display_name()
    }

    fn is_available_on_this_system(&self) -> bool;

    fn capabilities(&self) -> Capabilities;

    /// Valid engine choices for the active backend/distro (rendered in Settings).
    fn available_engines(&self) -> Vec<EngineOption>;

    /// Stable identifier of the currently active engine (e.g. `"direct"`, `"libalpm"`, `"dnf"`, `"apt"`).
    fn active_engine_id(&self) -> String;

    /// Switch sub-engine when supported (e.g. `Direct` <-> `Libalpm` on Arch).
    /// Returns an optional user-facing notice when the requested sub-engine is
    /// unavailable; no-op returning `None` on backends without sub-engines.
    fn set_sub_engine(&self, _engine: Engine) -> Option<String> {
        None
    }

    /// Switch engine by string identifier from Settings.
    fn set_engine_by_id(&self, engine_id: &str) -> Option<String> {
        if let Some(engine) = Engine::from_key(engine_id) {
            self.set_sub_engine(engine)
        } else {
            None
        }
    }

    /// A user-facing sentence for a saved engine id that is not offered by
    /// [`available_engines`](Self::available_engines) on this build (for
    /// example a saved `libalpm` choice on a build without that engine).
    /// `None` = nothing worth saying. Keeps engine-specific wording out of the UI.
    fn unavailable_engine_notice(&self, _engine_id: &str) -> Option<String> {
        None
    }

    /// Drop any engine-internal caches (for example cached taxonomy indexes).
    fn invalidate_caches(&self) {}

    // ── UI presentation hooks ──

    fn ui_metadata(&self) -> BackendUiMeta;

    fn package_url(&self, repo: &str, name: &str) -> String;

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

    fn list_categories(&self) -> Vec<TaxonomyEntry> {
        self.taxonomy_section(TaxonomyKind::Category)
    }

    fn list_groups(&self) -> Vec<TaxonomyEntry> {
        self.taxonomy_section(TaxonomyKind::Group)
    }

    fn list_repositories(&self) -> Vec<TaxonomyEntry> {
        self.taxonomy_section(TaxonomyKind::Repository)
    }

    fn repositories(&self) -> Vec<TaxonomyEntry> {
        self.list_repositories()
    }

    fn groups(&self) -> Vec<TaxonomyEntry> {
        self.list_groups()
    }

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
