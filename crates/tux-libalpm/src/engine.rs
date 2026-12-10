//! [`PackageEngine`] implementation for Arch Linux (`Direct` `pacman` CLI or
//! in-process `libalpm`, selectable via [`Engine`]).

use crate::engine_available;
#[cfg(feature = "libalpm")]
use crate::{Emitter, TxEvent};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(feature = "libalpm")]
use std::thread;
#[cfg(feature = "libalpm")]
use tux_abi::Operation;
use tux_abi::package_engine::{
    BackendUiMeta, EngineOption, LocalPackageInfo, OperationHandle, PackageEngine,
    TaxonomyPackages, TxEmitter, Weights,
};
#[cfg(feature = "libalpm")]
use tux_abi::package_engine::TxEvent as EngineTxEvent;
use tux_abi::{
    BackendKind, Capabilities, DowngradeEntry, Engine, Package, PackageDetails,
    RemoveMode, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};
use tux_pacman::PacmanEngine;

/// Arch Linux [`PackageEngine`] supporting `Engine::Direct` (via [`PacmanEngine`])
/// and `Engine::Libalpm` (when compiled with the `libalpm` Cargo feature).
pub struct ArchEngine {
    direct: PacmanEngine,
    active: AtomicU8,
}

impl Default for ArchEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchEngine {
    pub fn new() -> Self {
        Self {
            direct: PacmanEngine::new(),
            active: AtomicU8::new(Engine::Direct as u8),
        }
    }

    fn current_engine(&self) -> Engine {
        if cfg!(feature = "libalpm") && self.active.load(Ordering::SeqCst) == Engine::Libalpm as u8
        {
            Engine::Libalpm
        } else {
            Engine::Direct
        }
    }

    #[cfg(feature = "libalpm")]
    fn spawn_libalpm_tx(&self, op: Operation, emit: TxEmitter) -> OperationHandle {
        OperationHandle::spawned(thread::spawn(move || {
            let emitter = Emitter::new(move |ev| match ev {
                TxEvent::Output(text) => emit(EngineTxEvent::Output(text)),
                TxEvent::Progress(fraction) => emit(EngineTxEvent::Progress(fraction)),
            });
            crate::libalpm::run_privileged(&op, &emitter)
        }))
    }
}

/// Shown when a saved/requested `libalpm` choice cannot be honoured.
const LIBALPM_UNAVAILABLE: &str =
    "libalpm engine is unavailable in this build; using Direct (pacman commands).";

impl PackageEngine for ArchEngine {
    fn kind(&self) -> BackendKind {
        match self.current_engine() {
            Engine::Direct => BackendKind::Pacman,
            Engine::Libalpm => BackendKind::Libalpm,
        }
    }

    fn is_available_on_this_system(&self) -> bool {
        self.direct.is_available_on_this_system()
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::PACMAN
    }

    fn available_engines(&self) -> Vec<EngineOption> {
        let mut opts = self.direct.available_engines();
        if cfg!(feature = "libalpm") {
            opts.push(EngineOption {
                id: Engine::Libalpm.key().into(),
                label: "libalpm".into(),
                description: "Queries libalpm directly in-process.".into(),
                family: "arch".into(),
            });
        }
        opts
    }

    fn active_engine_id(&self) -> String {
        self.current_engine().key().into()
    }

    fn ui_metadata(&self) -> BackendUiMeta {
        let mut meta = self.direct.ui_metadata();
        if self.current_engine() == Engine::Libalpm {
            meta.console_title = "libalpm output".into();
        }
        meta
    }

    fn package_url(&self, repo: &str, name: &str) -> String {
        self.direct.package_url(repo, name)
    }

    fn unavailable_engine_notice(&self, engine_id: &str) -> Option<String> {
        if engine_id == Engine::Libalpm.key() && !engine_available(Engine::Libalpm) {
            Some(LIBALPM_UNAVAILABLE.into())
        } else {
            None
        }
    }

    fn set_sub_engine(&self, engine: Engine) -> Option<String> {
        let next = if engine_available(engine) {
            engine
        } else {
            Engine::Direct
        };
        self.active.store(next as u8, Ordering::SeqCst);
        crate::set_active(engine);
        self.invalidate_caches();
        if engine == Engine::Libalpm && !engine_available(engine) {
            Some(LIBALPM_UNAVAILABLE.into())
        } else {
            None
        }
    }

    fn invalidate_caches(&self) {
        self.direct.invalidate_caches();
    }

    fn search(&self, query: &str) -> Vec<Package> {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::search(query, tux_pacman::queries::SEARCH_LIMIT),
            _ => self.direct.search(query),
        }
    }

    fn packages_by_name(&self, names: &[String]) -> Vec<Package> {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::packages_by_name(names),
            _ => self.direct.packages_by_name(names),
        }
    }

    fn exact(&self, name: &str) -> Package {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::exact(name),
            _ => self.direct.exact(name),
        }
    }

    fn details(&self, name: &str) -> PackageDetails {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::details(name),
            _ => self.direct.details(name),
        }
    }

    fn local_package(&self, path: &str) -> Result<LocalPackageInfo, String> {
        self.direct.local_package(path)
    }

    fn is_valid_local_package(&self, path: &Path) -> bool {
        self.direct.is_valid_local_package(path)
    }

    fn installed_list(&self) -> Vec<Package> {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::installed_packages(),
            _ => self.direct.installed_list(),
        }
    }

    fn installed_names(&self) -> HashSet<String> {
        self.direct.installed_names()
    }

    fn updates(&self) -> Result<Vec<UpdateEntry>, String> {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::updates(),
            _ => self.direct.updates(),
        }
    }

    fn downgrade_check(&self) -> Result<Vec<DowngradeEntry>, String> {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => crate::libalpm::downgrades(),
            _ => self.direct.downgrade_check(),
        }
    }

    fn repositories(&self) -> Vec<TaxonomyEntry> {
        self.direct.repositories()
    }

    fn groups(&self) -> Vec<TaxonomyEntry> {
        self.direct.groups()
    }

    fn taxonomy(&self) -> Taxonomy {
        self.direct.taxonomy()
    }

    fn taxonomy_section(&self, kind: TaxonomyKind) -> Vec<TaxonomyEntry> {
        self.direct.taxonomy_section(kind)
    }

    fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages {
        self.direct.taxonomy_packages(kind, id)
    }

    fn install(&self, name: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => self.spawn_libalpm_tx(
                Operation::Install {
                    name: name.to_string(),
                },
                emit,
            ),
            _ => self.direct.install(name, weights, emit),
        }
    }

    fn install_file(&self, path: &str, weights: &Weights, emit: TxEmitter) -> OperationHandle {
        self.direct.install_file(path, weights, emit)
    }

    fn remove(&self, name: &str, mode: RemoveMode, emit: TxEmitter) -> OperationHandle {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => self.spawn_libalpm_tx(
                Operation::Remove {
                    name: name.to_string(),
                    mode,
                },
                emit,
            ),
            _ => self.direct.remove(name, mode, emit),
        }
    }

    fn system_upgrade(&self, emit: TxEmitter) -> OperationHandle {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => self.spawn_libalpm_tx(Operation::SystemUpgrade, emit),
            _ => self.direct.system_upgrade(emit),
        }
    }

    fn system_downgrade(&self, emit: TxEmitter) -> OperationHandle {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => self.spawn_libalpm_tx(Operation::SystemDowngrade, emit),
            _ => self.direct.system_downgrade(emit),
        }
    }

    fn downgrade(&self, packages: &[String], emit: TxEmitter) -> OperationHandle {
        match self.current_engine() {
            #[cfg(feature = "libalpm")]
            Engine::Libalpm => self.spawn_libalpm_tx(
                Operation::Downgrade {
                    packages: packages.to_vec(),
                },
                emit,
            ),
            _ => self.direct.downgrade(packages, emit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_engine_switches_sub_engine_cleanly() {
        let engine = ArchEngine::new();
        assert_eq!(engine.kind(), BackendKind::Pacman);
        assert!(engine.set_sub_engine(Engine::Direct).is_none());
        let notice = engine.set_sub_engine(Engine::Libalpm);
        if cfg!(feature = "libalpm") {
            assert!(notice.is_none());
            assert_eq!(engine.kind(), BackendKind::Libalpm);
        } else {
            assert!(notice.is_some());
            assert_eq!(engine.kind(), BackendKind::Pacman);
        }
        let _ = engine.set_sub_engine(Engine::Direct);
    }
}
