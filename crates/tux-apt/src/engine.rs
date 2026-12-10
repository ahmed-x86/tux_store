//! [`PackageEngine`] implementation for apt/dpkg.

use crate::taxonomy::{self, AptTaxonomyState};
use crate::transaction::{self, TxEvent as AptTxEvent};
use crate::{localdb, queries};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::package_engine::{
    emit_output, emit_progress, BackendUiMeta, EngineOption, LocalPackageInfo, OperationHandle,
    PackageEngine, TaxonomyPackages, TaxonomySourceLabels, TxEmitter, Weights,
};
use tux_abi::paths::in_path;
use tux_abi::sync::lock;
use tux_abi::text::url_encode;
use tux_abi::{
    BackendKind, Capabilities, DowngradeEntry, Operation, Package, PackageDetails, RemoveMode,
    Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};

/// `apt` / `dpkg` implementation of [`PackageEngine`].
#[derive(Default)]
pub struct AptEngine {
    taxonomy_cache: Mutex<HashMap<TaxonomyKind, Arc<AptTaxonomyState>>>,
}

impl AptEngine {
    pub fn new() -> Self {
        log::trace!("{}", crate::BACKEND_MARKER);
        Self::default()
    }

    fn cached_or_build(&self, kind: TaxonomyKind) -> Arc<AptTaxonomyState> {
        if let Some(state) = lock(&self.taxonomy_cache).get(&kind).cloned() {
            return state;
        }
        let state = Arc::new(taxonomy::build_section(kind));
        lock(&self.taxonomy_cache).insert(kind, state.clone());
        state
    }

    fn spawn_tx(&self, op: Operation, weights: Weights, emit: TxEmitter) -> OperationHandle {
        OperationHandle::spawned(thread::spawn(move || {
            let cb = Arc::new(move |ev: AptTxEvent| match ev {
                AptTxEvent::Output(text) => emit_output(&emit, text),
                AptTxEvent::Progress(fraction) => emit_progress(&emit, fraction),
            });
            transaction::run_transaction(&op, &weights, cb)
        }))
    }
}

impl PackageEngine for AptEngine {
    fn kind(&self) -> BackendKind {
        BackendKind::Apt
    }

    fn is_available_on_this_system(&self) -> bool {
        in_path("apt-get") || in_path("apt") || Path::new("/var/lib/dpkg/status").exists()
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::APT
    }

    fn invalidate_caches(&self) {
        lock(&self.taxonomy_cache).clear();
    }

    fn available_engines(&self) -> Vec<EngineOption> {
        vec![EngineOption {
            id: "apt".into(),
            label: "APT".into(),
            description: "Uses apt-cache / apt-get / dpkg.".into(),
            family: "deb".into(),
        }]
    }

    fn active_engine_id(&self) -> String {
        "apt".into()
    }

    fn ui_metadata(&self) -> BackendUiMeta {
        BackendUiMeta {
            console_title: "apt output".into(),
            taxonomy_source_labels: TaxonomySourceLabels {
                categories: "from AppStream".into(),
                groups: "from APT".into(),
                repositories: "from sources.list".into(),
            },
            no_plan_message: "APT could not build an install plan for this package (it may not be in the configured repositories).".into(),
            meta_remove_hint: "Removing the meta package alone leaves its members installed. Use Complete Uninstall to also remove members that nothing else needs and that were not installed explicitly.".into(),
            local_pkg_extensions: vec![".deb".into()],
            required_modules_hint: "Backend modules: libtux_search.so, libtux_install.so".into(),
        }
    }

    fn package_url(&self, _repo: &str, name: &str) -> String {
        let n = url_encode(name);
        let distro = std::fs::read_to_string("/etc/os-release")
            .unwrap_or_default()
            .to_lowercase();
        let host = if distro.contains("debian") {
            "https://packages.debian.org/search?keywords="
        } else {
            "https://packages.ubuntu.com/search?keywords="
        };
        format!("{host}{n}")
    }

    fn search(&self, query: &str) -> Vec<Package> {
        queries::search(query)
    }

    fn packages_by_name(&self, names: &[String]) -> Vec<Package> {
        queries::packages_by_name(names)
    }

    fn exact(&self, name: &str) -> Package {
        queries::exact(name)
    }

    fn details(&self, name: &str) -> PackageDetails {
        queries::details(name)
    }

    fn local_package(&self, path: &str) -> Result<LocalPackageInfo, String> {
        let (package, details, reinstall) = queries::local_package(path)?;
        Ok(LocalPackageInfo {
            package,
            details,
            reinstall,
        })
    }

    fn is_valid_local_package(&self, path: &Path) -> bool {
        path.is_absolute()
            && path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|f| f.ends_with(".deb") && f.len() > ".deb".len())
            && !path.to_string_lossy().chars().any(|c| c.is_control())
    }

    fn installed_list(&self) -> Vec<Package> {
        queries::installed_packages()
    }

    fn installed_names(&self) -> HashSet<String> {
        localdb::installed_names()
    }

    fn updates(&self) -> Result<Vec<UpdateEntry>, String> {
        queries::updates()
    }

    fn downgrade_check(&self) -> Result<Vec<DowngradeEntry>, String> {
        queries::downgrades()
    }

    fn repositories(&self) -> Vec<TaxonomyEntry> {
        self.taxonomy_section(TaxonomyKind::Repository)
    }

    fn groups(&self) -> Vec<TaxonomyEntry> {
        self.taxonomy_section(TaxonomyKind::Group)
    }

    fn taxonomy(&self) -> Taxonomy {
        let state = Arc::new(taxonomy::build());
        {
            let mut map = lock(&self.taxonomy_cache);
            map.insert(TaxonomyKind::Category, state.clone());
            map.insert(TaxonomyKind::Group, state.clone());
            map.insert(TaxonomyKind::Repository, state.clone());
        }
        state.message.clone()
    }

    fn taxonomy_section(&self, kind: TaxonomyKind) -> Vec<TaxonomyEntry> {
        self.cached_or_build(kind).section_entries(kind)
    }

    fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages {
        let state = self.cached_or_build(kind);
        taxonomy::packages_for_list(&state, kind, id)
    }

    fn install(&self, name: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.spawn_tx(
            Operation::Install {
                name: name.to_string(),
            },
            weights.clone(),
            emit,
        )
    }

    fn install_file(&self, path: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.spawn_tx(
            Operation::InstallFile {
                path: path.to_string(),
            },
            weights.clone(),
            emit,
        )
    }

    fn remove(&self, name: &str, mode: RemoveMode, emit: TxEmitter) -> OperationHandle {
        self.spawn_tx(
            Operation::Remove {
                name: name.to_string(),
                mode,
            },
            Weights::new(),
            emit,
        )
    }

    fn system_upgrade(&self, emit: TxEmitter) -> OperationHandle {
        self.spawn_tx(Operation::SystemUpgrade, Weights::new(), emit)
    }

    fn system_downgrade(&self, emit: TxEmitter) -> OperationHandle {
        self.spawn_tx(Operation::SystemDowngrade, Weights::new(), emit)
    }

    fn downgrade(&self, packages: &[String], emit: TxEmitter) -> OperationHandle {
        self.spawn_tx(
            Operation::Downgrade {
                packages: packages.to_vec(),
            },
            Weights::new(),
            emit,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tux_abi::Engine;

    #[test]
    fn apt_engine_validates_deb_files_only() {
        let engine = AptEngine::new();
        assert_eq!(engine.kind(), BackendKind::Apt);
        assert_eq!(engine.capabilities(), Capabilities::APT);
        assert!(engine.set_sub_engine(Engine::Libalpm).is_none());

        let dir = std::env::temp_dir();
        let deb = dir.join("tux-apt-test.deb");
        let pkg = dir.join("tux-apt-test.pkg.tar.zst");
        let rpm = dir.join("tux-apt-test.rpm");
        std::fs::write(&deb, b"x").unwrap();
        std::fs::write(&pkg, b"x").unwrap();
        std::fs::write(&rpm, b"x").unwrap();

        assert!(engine.is_valid_local_package(&deb));
        assert!(!engine.is_valid_local_package(&pkg));
        assert!(!engine.is_valid_local_package(&rpm));
        assert!(!engine.is_valid_local_package(Path::new("relative.deb")));

        let _ = std::fs::remove_file(&deb);
        let _ = std::fs::remove_file(&pkg);
        let _ = std::fs::remove_file(&rpm);
    }

    #[test]
    fn apt_engine_supports_sections_and_ignores_sub_engines() {
        let engine = AptEngine::new();
        assert_eq!(engine.active_engine_id(), "apt");
        assert!(engine.set_sub_engine(Engine::Libalpm).is_none());
        assert!(engine.downgrade_check().unwrap().is_empty());
    }
}
