//! [`PackageEngine`] reference implementation for pacman (Direct CLI).

use crate::taxonomy_state::{self, TaxonomyState};
use crate::{localdb, queries, transaction};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::package_engine::{
    BackendUiMeta, EngineOption, LocalPackageInfo, OperationHandle, PackageEngine,
    TaxonomyPackages, TaxonomySourceLabels, TxEmitter, Weights,
};
use tux_abi::paths::in_path;
use tux_abi::sync::lock;
use tux_abi::text::{is_local_package_file_name, url_encode};
use tux_abi::{
    BackendKind, Capabilities, DowngradeEntry, Engine, Operation, Package, PackageDetails,
    RemoveMode, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};

/// Direct `pacman` implementation of [`PackageEngine`].
#[derive(Default)]
pub struct PacmanEngine {
    taxonomy_cache: Mutex<HashMap<TaxonomyKind, Arc<TaxonomyState>>>,
}

impl PacmanEngine {
    pub fn new() -> Self {
        log::trace!("{}", crate::BACKEND_MARKER);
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

    fn is_available_on_this_system(&self) -> bool {
        Path::new("/var/lib/pacman").exists() || in_path("pacman")
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::PACMAN
    }

    fn available_engines(&self) -> Vec<EngineOption> {
        vec![EngineOption {
            id: Engine::Direct.key().into(),
            label: "Direct pacman".into(),
            description: "Spawns pacman commands per operation.".into(),
            family: "arch".into(),
        }]
    }

    fn active_engine_id(&self) -> String {
        Engine::Direct.key().into()
    }

    fn ui_metadata(&self) -> BackendUiMeta {
        BackendUiMeta {
            console_title: "pacman output".into(),
            taxonomy_source_labels: TaxonomySourceLabels {
                categories: "from AppStream".into(),
                groups: "from pacman".into(),
                repositories: "from pacman.conf".into(),
            },
            no_plan_message: "pacman could not build an install plan for this package (it is probably not in the official repositories).".into(),
            meta_remove_hint: "Removing the meta package alone leaves its members installed. Use Complete (-Rns) to also remove members that nothing else needs and that were not installed explicitly.".into(),
            local_pkg_extensions: vec![
                ".pkg.tar.zst".into(),
                ".pkg.tar.xz".into(),
                ".pkg.tar.gz".into(),
                ".pkg.tar.bz2".into(),
            ],
            required_modules_hint: "Backend modules: libtux_search.so, libtux_install.so".into(),
        }
    }

    fn package_url(&self, repo: &str, name: &str) -> String {
        arch_package_url(repo, name)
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

const ARCH_OFFICIAL_REPOS: [&str; 6] = [
    "core",
    "extra",
    "multilib",
    "testing",
    "extra-testing",
    "multilib-testing",
];

fn repo_server_from_pacman_conf(repo: &str) -> Option<String> {
    let conf = std::fs::read_to_string("/etc/pacman.conf").ok()?;
    let mut in_repo = false;
    for line in conf.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_repo = section == repo;
        } else if in_repo {
            if let Some(url) = line
                .strip_prefix("Server")
                .and_then(|l| l.trim_start().strip_prefix('='))
            {
                return Some(url.trim().replace("$repo", repo).replace("$arch", "x86_64"));
            }
        }
    }
    None
}

pub fn arch_package_url(repo: &str, name: &str) -> String {
    let n = url_encode(name);
    if ARCH_OFFICIAL_REPOS.contains(&repo) {
        return format!("https://archlinux.org/packages/{repo}/x86_64/{n}/");
    }
    if repo.contains("aur") {
        return format!("https://aur.archlinux.org/packages/{n}");
    }
    repo_server_from_pacman_conf(repo)
        .unwrap_or_else(|| format!("https://archlinux.org/packages/?q={n}"))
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

    #[test]
    fn arch_package_urls_encode_and_route() {
        assert_eq!(
            arch_package_url("extra", "vlc"),
            "https://archlinux.org/packages/extra/x86_64/vlc/"
        );
        assert_eq!(
            arch_package_url("aur", "foo"),
            "https://aur.archlinux.org/packages/foo"
        );
        assert_eq!(
            arch_package_url("extra", "gtk+"),
            "https://archlinux.org/packages/extra/x86_64/gtk%2B/"
        );
    }
}
