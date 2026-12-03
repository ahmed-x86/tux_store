//! [`PackageEngine`] reference implementation for pacman (Direct CLI).

use crate::taxonomy_state::{self, TaxonomyState};
use crate::{localdb, queries, transaction};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::sync::lock;
use tux_abi::text::is_local_package_file_name;
use tux_abi::{
    BackendKind, Capabilities, DowngradeEntry, Engine, Operation, Package, PackageDetails,
    RemoveMode, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};
use tux_prime_package_manager::{
    LocalPackageInfo, OperationHandle, PackageEngine, TaxonomyPackages, TxEmitter, Weights,
};

/// Direct `pacman` implementation of [`PackageEngine`].
#[derive(Default)]
pub struct PacmanEngine {
    taxonomy_cache: Mutex<HashMap<TaxonomyKind, Arc<TaxonomyState>>>,
}

impl PacmanEngine {
    pub fn new() -> Self {
        Self::default()
    }

    fn cached_or_build(&self, kind: TaxonomyKind) -> Arc<TaxonomyState> {
        if let Some(state) = lock(&self.taxonomy_cache).get(&kind).cloned() {
            return state;
        }
        let state = Arc::new(taxonomy_state::build_section(kind));
        lock(&self.taxonomy_cache).insert(kind, state.clone());
        state
    }

    fn spawn_tx(&self, op: Operation, weights: Weights, emit: TxEmitter) -> OperationHandle {
        OperationHandle::spawned(thread::spawn(move || {
            transaction::run_transaction(&op, &weights, &emit)
        }))
    }
}

impl PackageEngine for PacmanEngine {
    fn kind(&self) -> BackendKind {
        BackendKind::Pacman
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::PACMAN
    }

    fn set_sub_engine(&self, engine: Engine) -> Option<String> {
        self.invalidate_caches();
        if engine == Engine::Libalpm {
            Some("libalpm engine is unavailable in this build; using Direct (pacman commands).".into())
        } else {
            None
        }
    }

    fn invalidate_caches(&self) {
        lock(&self.taxonomy_cache).clear();
    }

    fn search(&self, query: &str) -> Vec<Package> {
        queries::search(query, queries::SEARCH_LIMIT)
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
                .is_some_and(is_local_package_file_name)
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
        let state = Arc::new(taxonomy_state::build());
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
        taxonomy_state::packages_for_list(&state, kind, id)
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

    #[test]
    fn pacman_engine_validates_arch_local_archives_only() {
        let engine = PacmanEngine::new();
        assert_eq!(engine.kind(), BackendKind::Pacman);
        assert_eq!(engine.capabilities(), Capabilities::PACMAN);

        let dir = std::env::temp_dir();
        let pkg = dir.join("tux-pacman-test.pkg.tar.zst");
        let deb = dir.join("tux-pacman-test.deb");
        let rpm = dir.join("tux-pacman-test.rpm");
        std::fs::write(&pkg, b"x").unwrap();
        std::fs::write(&deb, b"x").unwrap();
        std::fs::write(&rpm, b"x").unwrap();

        assert!(engine.is_valid_local_package(&pkg));
        assert!(!engine.is_valid_local_package(&deb));
        assert!(!engine.is_valid_local_package(&rpm));
        assert!(!engine.is_valid_local_package(Path::new("relative.pkg.tar.zst")));

        let _ = std::fs::remove_file(&pkg);
        let _ = std::fs::remove_file(&deb);
        let _ = std::fs::remove_file(&rpm);
    }

    #[test]
    fn pacman_engine_reports_unavailable_libalpm_on_sub_engine_switch() {
        let engine = PacmanEngine::new();
        assert!(engine.set_sub_engine(Engine::Direct).is_none());
        assert!(engine.set_sub_engine(Engine::Libalpm).is_some());
    }
}
