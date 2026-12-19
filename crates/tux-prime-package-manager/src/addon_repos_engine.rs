//! `AddonReposEngine`: the last layer between the bus modules and whichever
//! concrete package backend is selected.
//!
//! It forwards every call to the inner engine unchanged, except the taxonomy:
//! the data-driven **add-on repositories** (`addon-repos`) are prepended to the
//! Repositories section, and a request for one of their ids is answered here
//! instead of reaching a backend. This keeps every backend ignorant of
//! add-on repositories, so adding a new package manager never means adding
//! add-on-repository code to it: it only has to implement [`PackageEngine`].

use addon_repos::AddonRepoIndex;
use std::collections::HashSet;
use std::path::Path;
use tux_abi::package_engine::{
    BackendUiMeta, EngineOption, LocalPackageInfo, OperationHandle, PackageEngine,
    TaxonomyPackages, TxEmitter, Weights,
};
use tux_abi::{
    Capabilities, DowngradeEntry, Engine, Operation, Package, PackageDetails, RemoveMode,
    Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};

/// Wraps one backend engine and adds the add-on repositories to it.
pub struct AddonReposEngine {
    inner: Box<dyn PackageEngine>,
}

impl AddonReposEngine {
    pub fn new(inner: Box<dyn PackageEngine>) -> Self {
        Self { inner }
    }

    /// The add-on repositories of the active backend, with their members.
    fn addon_repos(&self) -> AddonRepoIndex {
        AddonRepoIndex::load_for(self.inner.kind())
    }
}

impl PackageEngine for AddonReposEngine {
    fn kind(&self) -> tux_abi::BackendKind {
        self.inner.kind()
    }

    fn is_available_on_this_system(&self) -> bool {
        self.inner.is_available_on_this_system()
    }

    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn available_engines(&self) -> Vec<EngineOption> {
        self.inner.available_engines()
    }

    fn active_engine_id(&self) -> String {
        self.inner.active_engine_id()
    }

    fn set_sub_engine(&self, engine: Engine) -> Option<String> {
        self.inner.set_sub_engine(engine)
    }

    fn unavailable_engine_notice(&self, engine_id: &str) -> Option<String> {
        self.inner.unavailable_engine_notice(engine_id)
    }

    fn invalidate_caches(&self) {
        self.inner.invalidate_caches();
    }

    fn ui_metadata(&self) -> BackendUiMeta {
        self.inner.ui_metadata()
    }

    fn package_url(&self, repo: &str, name: &str) -> String {
        self.inner.package_url(repo, name)
    }

    fn search(&self, query: &str) -> Vec<Package> {
        self.inner.search(query)
    }

    fn packages_by_name(&self, names: &[String]) -> Vec<Package> {
        self.inner.packages_by_name(names)
    }

    fn exact(&self, name: &str) -> Package {
        self.inner.exact(name)
    }

    fn details(&self, name: &str) -> PackageDetails {
        self.inner.details(name)
    }

    fn local_package(&self, path: &str) -> Result<LocalPackageInfo, String> {
        self.inner.local_package(path)
    }

    fn is_valid_local_package(&self, path: &Path) -> bool {
        self.inner.is_valid_local_package(path)
    }

    fn installed_list(&self) -> Vec<Package> {
        self.inner.installed_list()
    }

    fn installed_names(&self) -> HashSet<String> {
        self.inner.installed_names()
    }

    fn updates(&self) -> Result<Vec<UpdateEntry>, String> {
        self.inner.updates()
    }

    fn downgrade_check(&self) -> Result<Vec<DowngradeEntry>, String> {
        self.inner.downgrade_check()
    }

    fn taxonomy(&self) -> Taxonomy {
        let mut taxonomy = self.inner.taxonomy();
        let addon = self.addon_repos();
        let mut repositories = addon.entries();
        repositories.append(&mut taxonomy.repositories);
        taxonomy.repositories = repositories;
        taxonomy
    }

    fn taxonomy_section(&self, kind: TaxonomyKind) -> Vec<TaxonomyEntry> {
        let entries = self.inner.taxonomy_section(kind);
        if kind != TaxonomyKind::Repository {
            return entries;
        }
        let addon = self.addon_repos();
        let mut repositories = addon.entries();
        repositories.extend(entries);
        repositories
    }

    fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages {
        if kind == TaxonomyKind::Repository {
            let addon = self.addon_repos();
            if let Some(packages) = addon.packages(id) {
                let installed = packages.iter().filter(|p| p.installed).count();
                return TaxonomyPackages {
                    kind,
                    id: id.to_string(),
                    title: addon.title(id).unwrap_or_else(|| id.to_string()),
                    subtitle: addon_repos::counts(packages.len(), installed),
                    packages,
                };
            }
        }
        self.inner.taxonomy_packages(kind, id)
    }

    fn install(&self, name: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.inner.install(name, weights, emit)
    }

    fn install_file(&self, path: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.inner.install_file(path, weights, emit)
    }

    fn remove(&self, name: &str, mode: RemoveMode, emit: TxEmitter) -> OperationHandle {
        self.inner.remove(name, mode, emit)
    }

    fn system_upgrade(&self, emit: TxEmitter) -> OperationHandle {
        self.inner.system_upgrade(emit)
    }

    fn system_downgrade(&self, emit: TxEmitter) -> OperationHandle {
        self.inner.system_downgrade(emit)
    }

    fn downgrade(&self, packages: &[String], emit: TxEmitter) -> OperationHandle {
        self.inner.downgrade(packages, emit)
    }

    fn run_operation(&self, op: &Operation, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.inner.run_operation(op, weights, emit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AddonsOnlyEngine;

    #[test]
    fn addon_repositories_are_added_without_touching_the_backend() {
        // AddonsOnlyEngine is a real backend engine with an empty taxonomy.
        let engine = AddonReposEngine::new(Box::new(AddonsOnlyEngine::new(
            tux_abi::BackendKind::Pacman,
        )));
        if AddonRepoIndex::load_for(tux_abi::BackendKind::Pacman)
            .repos
            .is_empty()
        {
            return; // running without the shipped data tree
        }
        let rows = engine.taxonomy_section(TaxonomyKind::Repository);
        assert!(rows.iter().any(|r| r.id == "addon-repo:ahmed-x86" && r.title == "Ahmed X86"));

        let list = engine.taxonomy_packages(TaxonomyKind::Repository, "addon-repo:ahmed-x86");
        assert_eq!(list.title, "Ahmed X86");
        assert!(list.packages.iter().any(|p| p.name == "crabdisk-id-1"));
        assert!(list.packages.iter().any(|p| p.name == "nazra-id-1"));

        // An ordinary repository id still reaches the backend.
        assert_eq!(
            engine.taxonomy_packages(TaxonomyKind::Repository, "core").title,
            "core"
        );
    }
}
