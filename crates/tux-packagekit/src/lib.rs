//! PackageKit engine — **scaffold**.
//!
//! PackageKit can talk to both apt and dnf, so on Debian/Ubuntu/Fedora it is an
//! alternative to the native `tux-apt` / `tux-dnf` engines: same ecosystem
//! family (`deb` / `rpm`), different engine. This crate follows the four-step
//! recipe in `DOCS/ENGINE_TRAIT.md` but is intentionally not functional yet:
//!
//! * it only reports whether `pkcon` is installed;
//! * every query returns an empty answer and every transaction reports that it
//!   is unsupported (`Capabilities::NONE`), exactly like `AddonsOnlyEngine`;
//! * the engine registry in `tux-prime-package-manager` marks it
//!   `selectable: false`, so Settings never offers a choice that cannot work.
//!
//! The planned transport is the `pkcon` command line (no C library, consistent
//! with the other backends); a D-Bus client is the alternative if `pkcon`
//! output proves too coarse. That decision belongs to the real implementation.

use std::collections::HashSet;
use std::path::Path;
use tux_abi::backend::BackendKind;
use tux_abi::package_engine::{family, *};
use tux_abi::paths::in_path;
use tux_abi::{
    Capabilities, DowngradeEntry, Package, PackageDetails, RemoveMode, Taxonomy, TaxonomyEntry,
    TaxonomyKind, UpdateEntry,
};

/// Unique string compiled into every binary that links this crate
/// (see `packaging/verify-build.sh`).
pub const BACKEND_MARKER: &str = "tux-backend-marker:packagekit";

/// Stable engine id used in `config.json` and `EngineOption::id`.
pub const ENGINE_ID: &str = "packagekit";

/// PackageKit serving one ecosystem family (`Apt` -> deb, `Dnf` -> rpm).
#[derive(Debug, Clone, Copy)]
pub struct PackageKitEngine {
    serves: BackendKind,
}

impl PackageKitEngine {
    /// `serves` is the ecosystem whose packages this engine would manage; the
    /// catalogs, scripts and hidden lists are keyed by it.
    pub fn new(serves: BackendKind) -> Self {
        log::trace!("{}", BACKEND_MARKER);
        Self { serves }
    }

    /// Ecosystems PackageKit can serve, for the engine registry.
    pub fn families() -> [BackendKind; 2] {
        [BackendKind::Apt, BackendKind::Dnf]
    }

    fn unsupported_handle(&self, emit: &TxEmitter) -> OperationHandle {
        emit_output(
            emit,
            "PackageKit support is not implemented yet.\n".to_string(),
        );
        OperationHandle::finished(-1)
    }
}

impl PackageEngine for PackageKitEngine {
    fn kind(&self) -> BackendKind {
        self.serves
    }

    fn display_name(&self) -> &'static str {
        "PackageKit"
    }

    fn is_available_on_this_system(&self) -> bool {
        in_path("pkcon")
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::NONE
    }

    fn available_engines(&self) -> Vec<EngineOption> {
        vec![EngineOption {
            id: ENGINE_ID.into(),
            label: "PackageKit".into(),
            description: "Not implemented yet (scaffold).".into(),
            family: family::of(self.serves).into(),
        }]
    }

    fn active_engine_id(&self) -> String {
        ENGINE_ID.into()
    }

    fn ui_metadata(&self) -> BackendUiMeta {
        BackendUiMeta {
            console_title: "PackageKit output".into(),
            taxonomy_source_labels: TaxonomySourceLabels {
                categories: "from AppStream".into(),
                groups: "from PackageKit".into(),
                repositories: "from PackageKit".into(),
            },
            no_plan_message: "PackageKit does not support package install plans yet.".into(),
            meta_remove_hint: "Removing the meta package alone leaves its members installed."
                .into(),
            local_pkg_extensions: Vec::new(),
            required_modules_hint: "PackageKit scaffold: add-ons only".into(),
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
            "PackageKit"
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

    #[test]
    fn scaffold_is_inert_and_reports_its_family() {
        for (kind, fam) in [(BackendKind::Apt, "deb"), (BackendKind::Dnf, "rpm")] {
            let e = PackageKitEngine::new(kind);
            assert_eq!(e.kind(), kind);
            assert_eq!(e.capabilities(), Capabilities::NONE);
            assert!(e.search("vlc").is_empty());
            let opts = e.available_engines();
            assert_eq!(opts.len(), 1);
            assert_eq!(opts[0].family, fam);
            assert_eq!(e.active_engine_id(), ENGINE_ID);
        }
    }
}
