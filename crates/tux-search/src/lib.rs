//! `libtux_search.so` — answers every "what packages are there?" question.
//!
//! Handles: `HomeRequested`, `SearchRequested`, `DetailsRequested`, `ScriptInfoRequested`,
//! `ExactRequested`, `LocalPackageRequested`, `AddonsRequested`, `InstalledRequested`,
//! `UpdatesRequested`, `DowngradeCheckRequested`, `TaxonomyRequested`,
//! `TaxonomySectionRequested`, `TaxonomyPackagesRequested`, `EngineChanged`.
//! Drops its caches on `OperationFinished`, `ScriptEnded`, `ClearIconCache`,
//! and `EngineChanged`.
//!
//! Each request runs on its own short-lived thread so `on_message` never
//! blocks the bus. All package-manager operations go strictly through
//! [`PackageEngine`].

mod catalog;
mod normalize;
mod second;

pub use normalize::normalize_arabic;

use catalog::{Catalog, LazyCatalog};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tux_abi::sync::lock;
use tux_abi::text::is_valid_package_name;
use tux_abi::{
    paths, Bus, Feature, Message, Module, Package, PackageDetails, ScriptInfo, Section,
    TaxonomyKind,
};
use tux_prime_package_manager::PackageEngine;

const DETAILS_TTL: Duration = Duration::from_secs(60);
const DETAILS_CACHE_MAX: usize = 12;

pub struct SearchModule {
    bus: Bus,
    engine: Arc<dyn PackageEngine>,
    catalog: Arc<LazyCatalog>,
    home_cache: Arc<Mutex<Option<Vec<Section>>>>,
    details_cache: Arc<Mutex<HashMap<String, (Instant, PackageDetails)>>>,
    /// Package whose details were requested most recently (the open page);
    /// memory pressure keeps only this entry.
    current_details: Arc<Mutex<Option<String>>>,
    /// Newest search wins: older ones skip publishing their (stale) results.
    search_gen: Arc<AtomicU64>,
    /// Secondary package managers compiled into this build (Flatpak, …).
    second: second::Managers,
}

impl Module for SearchModule {
    fn create(bus: Bus) -> Self {
        Self::with_engine(bus, Arc::from(tux_prime_package_manager::detect_engine()))
    }

    fn on_message(&self, msg: Message) {
        match msg {
            Message::EngineChanged { engine, engine_id } => {
                let notice = if engine_id.is_empty() {
                    self.engine.set_sub_engine(engine)
                } else {
                    self.engine.set_engine_by_id(&engine_id)
                };
                if let Some(text) = notice {
                    self.bus.publish(&Message::Notice { text });
                }
                *lock(&self.home_cache) = None;
                lock(&self.details_cache).clear();
                *lock(&self.current_details) = None;
                self.engine.invalidate_caches();
                self.search_gen.fetch_add(1, Ordering::SeqCst);
            }
            Message::HomeRequested => {
                if self.supports(Feature::Search) {
                    self.home();
                }
            }
            Message::SearchRequested { query } => {
                if self.supports(Feature::Search) {
                    self.search(query);
                }
            }
            Message::DetailsRequested { name } => {
                if self.supports(Feature::Details) {
                    self.details(name);
                }
            }
            Message::ScriptInfoRequested { id } => {
                let info = self
                    .catalog
                    .scripts
                    .iter()
                    .find(|l| l.script.id == id)
                    .map(script_info);
                self.bus.publish(&Message::ScriptInfoReady { id, info });
            }
            Message::ExactRequested { name } => {
                if self.supports(Feature::Details) {
                    self.exact(name);
                } else if self.scripts_only() {
                    self.exact_script(name);
                }
            }
            Message::LocalPackageRequested { path } => {
                if self.supports(Feature::Details) {
                    self.local_package(path);
                }
            }
            Message::AddonsRequested { package } => {
                if self.supports(Feature::Addons) {
                    self.addons(package);
                }
            }
            Message::InstalledRequested => {
                if self.supports(Feature::InstalledList) {
                    self.installed();
                }
            }
            Message::UpdatesRequested => {
                if self.supports(Feature::Updates) {
                    self.updates();
                }
            }
            Message::DowngradeCheckRequested => {
                if self.supports(Feature::Downgrade) {
                    self.downgrades();
                }
            }
            Message::TaxonomyRequested => {
                if self.supports(Feature::Categories) {
                    self.taxonomy();
                }
            }
            Message::TaxonomySectionRequested { kind } => {
                if self.supports(taxonomy_feature(kind)) {
                    self.taxonomy_section(kind);
                }
            }
            Message::TaxonomyPackagesRequested { kind, id } => {
                if self.supports(taxonomy_feature(kind)) {
                    self.taxonomy_packages(kind, id);
                }
            }
            Message::SecondOperationFinished { .. } => {
                for m in &self.second {
                    m.invalidate_caches();
                }
            }
            Message::OperationFinished { .. }
            | Message::ScriptEnded { .. }
            | Message::ClearIconCache => {
                *lock(&self.home_cache) = None;
                lock(&self.details_cache).clear();
                self.engine.invalidate_caches();
                for m in &self.second {
                    m.invalidate_caches();
                }
            }
            Message::MemoryTick { rss_kb, budget_kb } => {
                // Over budget: shed every cached details page except the open
                // one. The Home cache is small and untouched.
                if rss_kb > budget_kb {
                    for m in &self.second {
                        m.shed_caches();
                    }
                    let open = lock(&self.current_details).clone();
                    let mut cache = lock(&self.details_cache);
                    if cache.len() > 1 {
                        let before = cache.len();
                        cache.retain(|name, _| Some(name) == open.as_ref());
                        log::info!(
                            "[mem] tux-search evicted {} details entr{} (open: {})",
                            before - cache.len(),
                            if before - cache.len() == 1 { "y" } else { "ies" },
                            open.as_deref().unwrap_or("-")
                        );
                    }
                }
            }
            msg @ (Message::SecondSearchRequested { .. }
            | Message::SecondDiscoverRequested { .. }
            | Message::SecondDetailsRequested { .. }
            | Message::SecondInstalledRequested { .. }
            | Message::SecondUpdatesRequested { .. }
            | Message::SecondAddonsRequested { .. }
            | Message::SecondRemotesRequested { .. }
            | Message::SecondStatusRequested { .. }
            | Message::SecondLocalFileRequested { .. }
            | Message::SecondUnusedRequested { .. }) => {
                second::handle(&self.second, self.bus, msg);
            }
            _ => {}
        }
    }
}

impl SearchModule {
    fn with_engine(bus: Bus, engine: Arc<dyn PackageEngine>) -> Self {
        // Read on first use (see `LazyCatalog`), not here: `create()` runs on the
        // host's main thread before the window opens.
        let catalog = Arc::new(LazyCatalog::new(paths::data_dir(), engine.kind()));
        Self {
            bus,
            engine,
            catalog,
            home_cache: Arc::default(),
            details_cache: Arc::default(),
            current_details: Arc::default(),
            search_gen: Arc::default(),
            second: second::registry(),
        }
    }

    /// True when the active engine can answer `feature`. Otherwise publish the
    /// typed "unsupported" answer and let the caller stop.
    ///
    /// An add-ons-only manager has no package features, so Search and Home are
    /// answered with the add-on packages only, never with package-manager results.
    fn supports(&self, feature: Feature) -> bool {
        if self.engine.capabilities().supports(feature) {
            return true;
        }
        if self.scripts_only() && matches!(feature, Feature::Search | Feature::Addons) {
            return true;
        }
        self.bus.publish(&Message::Unsupported {
            backend: self.engine.kind(),
            feature,
        });
        false
    }

    fn scripts_only(&self) -> bool {
        let caps = self.engine.capabilities();
        caps.addons && !caps.search && !caps.install
    }

    fn home(&self) {
        let (bus, engine, catalog, cache) = (
            self.bus,
            self.engine.clone(),
            self.catalog.clone(),
            self.home_cache.clone(),
        );
        let scripts_only = self.scripts_only();
        thread::spawn(move || {
            let cached = lock(&cache).clone();
            let sections = match cached {
                Some(mut secs) => {
                    // Cheap: refresh only the installed flags.
                    let installed = if scripts_only {
                        HashSet::new()
                    } else {
                        engine.installed_names()
                    };
                    for p in secs.iter_mut().flat_map(|s| s.packages.iter_mut()) {
                        p.installed = installed.contains(&p.name);
                    }
                    secs
                }
                None => {
                    let secs = build_home(engine.as_ref(), &*catalog, scripts_only);
                    *lock(&cache) = Some(secs.clone());
                    secs
                }
            };
            bus.publish(&Message::HomeReady { sections });
        });
    }

    fn search(&self, query: String) {
        let my_gen = self.search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let (bus, engine, latest, catalog) = (
            self.bus,
            self.engine.clone(),
            self.search_gen.clone(),
            self.catalog.clone(),
        );
        let scripts_only = self.scripts_only();
        thread::spawn(move || {
            // Scripts that match come first, then the engine results. With no
            // package adapter only the scripts are answered.
            let mut packages = catalog.scripts_matching(&query);
            if !scripts_only {
                let found = engine.search(&query);
                packages.extend(catalog.filter_visible(found));
            }
            if latest.load(Ordering::SeqCst) == my_gen {
                bus.publish(&Message::SearchResults { query, packages });
            }
        });
    }

    fn details(&self, name: String) {
        if !is_valid_package_name(&name) || self.catalog.is_hidden(&name) {
            return;
        }
        // The most recently requested package is the one on screen; memory
        // pressure keeps only its entry.
        *lock(&self.current_details) = Some(name.clone());
        let (bus, engine, catalog, cache) = (
            self.bus,
            self.engine.clone(),
            self.catalog.clone(),
            self.details_cache.clone(),
        );
        thread::spawn(move || {
            let fresh = lock(&cache)
                .get(&name)
                .filter(|(at, _)| at.elapsed() < DETAILS_TTL)
                .map(|(_, d)| d.clone());
            let details = fresh.unwrap_or_else(|| {
                let d = engine.details(&name);
                let mut g = lock(&cache);
                if g.len() >= DETAILS_CACHE_MAX {
                    g.clear();
                }
                g.insert(name.clone(), (Instant::now(), d.clone()));
                d
            });
            let special = catalog.special_for(&name);
            bus.publish(&Message::DetailsReady {
                name,
                details,
                special,
            });
        });
    }

    fn exact(&self, name: String) {
        if !is_valid_package_name(&name) || self.catalog.is_hidden(&name) {
            return;
        }
        let (bus, engine) = (self.bus, self.engine.clone());
        thread::spawn(move || {
            bus.publish(&Message::ExactReady {
                package: engine.exact(&name),
            });
        });
    }

    /// `openpackage <script-id>` on a manager without package support.
    fn exact_script(&self, name: String) {
        let package = self
            .catalog
            .scripts
            .iter()
            .find(|l| l.script.id == name && !self.catalog.is_hidden(&name))
            .map(|l| l.script.package());
        if let Some(package) = package {
            self.bus.publish(&Message::ExactReady { package });
        }
    }

    fn local_package(&self, path: String) {
        let (bus, engine) = (self.bus, self.engine.clone());
        thread::spawn(move || {
            let (package, details, error, reinstall) = match engine.local_package(&path) {
                Ok(info) => (info.package, info.details, None, info.reinstall),
                Err(error) => {
                    log::warn!("local package file: {error}");
                    (
                        Package::default(),
                        PackageDetails::default(),
                        Some(error),
                        false,
                    )
                }
            };
            bus.publish(&Message::LocalPackageReady {
                path,
                package,
                details,
                error,
                reinstall,
            });
        });
    }

    fn addons(&self, package: String) {
        let names = self.catalog.addon_names(&package);
        if names.is_empty() {
            return;
        }
        if self.scripts_only() {
            // Standalone scripts have no package add-on list.
            self.bus.publish(&Message::AddonsReady {
                package,
                packages: Vec::new(),
            });
            return;
        }
        let (bus, engine, catalog) = (self.bus, self.engine.clone(), self.catalog.clone());
        thread::spawn(move || {
            let found = engine.packages_by_name(&names);
            let packages = catalog.filter_visible(found);
            bus.publish(&Message::AddonsReady { package, packages });
        });
    }

    fn installed(&self) {
        let (bus, engine, catalog) = (self.bus, self.engine.clone(), self.catalog.clone());
        thread::spawn(move || {
            let found = engine.installed_list();
            let mut packages = catalog.filter_installed(found);
            packages.extend(catalog.installed_addons());
            bus.publish(&Message::InstalledReady { packages });
        });
    }

    fn updates(&self) {
        let (bus, engine) = (self.bus, self.engine.clone());
        thread::spawn(move || {
            let msg = match engine.updates() {
                Ok(updates) => Message::UpdatesReady {
                    updates,
                    error: None,
                },
                Err(error) => Message::UpdatesReady {
                    updates: Vec::new(),
                    error: Some(error),
                },
            };
            bus.publish(&msg);
        });
    }

    /// Installed packages that are newer than their sync-repository version.
    /// The UI asks this before a system update and offers the three choices.
    fn downgrades(&self) {
        let (bus, engine) = (self.bus, self.engine.clone());
        thread::spawn(move || {
            let msg = match engine.downgrade_check() {
                Ok(packages) => Message::DowngradeCheckReady {
                    packages,
                    error: None,
                },
                Err(error) => Message::DowngradeCheckReady {
                    packages: Vec::new(),
                    error: Some(error),
                },
            };
            bus.publish(&msg);
        });
    }

    // ── the side menu: repositories, groups, categories ──

    /// Every section at once; kept for `TaxonomyRequested` callers.
    fn taxonomy(&self) {
        let (bus, engine) = (self.bus, self.engine.clone());
        thread::spawn(move || {
            let taxonomy = engine.taxonomy();
            bus.publish(&Message::TaxonomyReady { taxonomy });
        });
    }

    /// Discover just one section (the page the user opened).
    fn taxonomy_section(&self, kind: TaxonomyKind) {
        let (bus, engine) = (self.bus, self.engine.clone());
        thread::spawn(move || {
            let entries = engine.taxonomy_section(kind);
            bus.publish(&Message::TaxonomySectionReady { kind, entries });
        });
    }

    fn taxonomy_packages(&self, kind: TaxonomyKind, id: String) {
        let (bus, engine, catalog) = (self.bus, self.engine.clone(), self.catalog.clone());
        thread::spawn(move || {
            let res = engine.taxonomy_packages(kind, &id);
            bus.publish(&Message::TaxonomyPackagesReady {
                kind: res.kind,
                id: res.id,
                title: res.title,
                subtitle: res.subtitle,
                packages: catalog.filter_visible(res.packages),
            });
        });
    }
}

/// The capability a side-menu section needs.
fn taxonomy_feature(kind: TaxonomyKind) -> Feature {
    match kind {
        TaxonomyKind::Category => Feature::Categories,
        TaxonomyKind::Group => Feature::TaxonomyGroups,
        TaxonomyKind::Repository => Feature::TaxonomyRepositories,
    }
}

fn cover_candidates(folder: &str) -> Vec<String> {
    match folder {
        "codium" => vec!["codium".into(), "vscodium".into(), "codium-bin".into()],
        "transmission" => vec![
            "transmission".into(),
            "transmission-gtk".into(),
            "transmission-qt".into(),
        ],
        other => vec![other.to_string()],
    }
}

fn scan_cover_folders() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(tux_abi::paths::data_dir().join("images/cover")) else {
        return Vec::new();
    };
    let mut folders: Vec<String> = rd
        .flatten()
        .filter(|d| d.path().is_dir())
        .filter_map(|d| d.file_name().into_string().ok())
        .collect();
    folders.sort();
    // Keep steam at the front of the featured row when present.
    if let Some(pos) = folders.iter().position(|f| f == "steam") {
        let steam = folders.remove(pos);
        folders.insert(0, steam);
    }
    folders
}

/// One `packages_by_name` lookup for the whole curated list, then split into
/// A `categories.json` entry can point to a non-native package page:
/// `flatpak/<app-id>` or `script/<script-id>`. It is shown as a normal card;
/// the UI opens the Flatpak or add-on page for it.
fn virtual_package(catalog: &Catalog, name: &str) -> Option<Package> {
    if let Some(rest) = name.strip_prefix("flatpak/") {
        if rest.is_empty() {
            return None;
        }
        let id = rest.strip_prefix("runtime/").unwrap_or(rest);
        return Some(Package {
            name: name.to_string(),
            title: id.to_string(),
            repo: "flatpak".into(),
            description: "Flatpak package".into(),
            ..Default::default()
        });
    }
    if let Some(id) = name.strip_prefix("script/") {
        if id.is_empty() {
            return None;
        }
        let script = catalog.scripts.iter().find(|l| l.script.id == id)?;
        let mut pkg = script.script.package();
        pkg.name = name.to_string();
        return Some(pkg);
    }
    None
}

/// sections. On a manager with no package adapter only the script shelf is built.
fn build_home(engine: &dyn PackageEngine, catalog: &Catalog, scripts_only: bool) -> Vec<Section> {
    let cover_folders = scan_cover_folders();
    let mut sections: Vec<Section> = if scripts_only {
        Vec::new()
    } else {
        let mut all = catalog.all_package_names();
        for folder in &cover_folders {
            all.extend(cover_candidates(folder));
        }
        all.sort();
        all.dedup();

        let by_name: HashMap<String, Package> = engine
            .packages_by_name(&all)
            .into_iter()
            .map(|p| (p.name.clone(), p))
            .collect();
        let mut out: Vec<Section> = catalog
            .sections
            .iter()
            .map(|def| Section {
                id: def.id.clone(),
                title: def.title.clone(),
                packages: def
                    .packages
                    .iter()
                    .filter_map(|n| {
                        by_name.get(n).cloned().or_else(|| virtual_package(catalog, n))
                    })
                    .collect(),
            })
            .collect();

        let featured_pkgs: Vec<Package> = catalog.filter_visible(
            cover_folders
                .iter()
                .filter_map(|folder| {
                    cover_candidates(folder)
                        .into_iter()
                        .find_map(|cand| by_name.get(&cand).cloned())
                })
                .collect(),
        );
        if !featured_pkgs.is_empty() {
            out.push(Section {
                id: "featured".into(),
                title: "Featured".into(),
                packages: featured_pkgs,
            });
        }
        out
    };
    let scripts = catalog.home_scripts();
    if !scripts.is_empty() {
        sections.push(Section {
            id: "scripts".into(),
            title: "Add-on packages".into(),
            packages: scripts,
        });
    }
    sections
}

tux_abi::export_module!(SearchModule, "search");

/// Free space (for normal users) on `/`, or 0 when it cannot be read.
fn free_bytes_on_root() -> u64 {
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `st` is a valid out-pointer and the path is a NUL-terminated literal.
    let rc = unsafe { libc::statvfs(c"/".as_ptr(), &mut st) };
    if rc != 0 {
        return 0;
    }
    (st.f_bavail as u64).saturating_mul(st.f_frsize as u64)
}

fn script_info(l: &tux_abi::script::LoadedScript) -> ScriptInfo {
    let s = &l.script;
    let storage = s.info.clone().unwrap_or_default();
    let user = l.origin == tux_abi::script::Origin::User;
    let rc = tux_abi::receipt::load(&s.id).filter(|r| r.complete);
    ScriptInfo {
        author: s.author.clone(),
        user_script: user,
        root_commands: s.root_command_summaries().len(),
        path: l.path.display().to_string(),
        download_mb: storage.download_mb.as_ref().and_then(|d| d.fixed()),
        extracted_mb: storage.extracted_mb.as_ref().and_then(|d| d.fixed()),
        installed_mb: storage.installed_mb.as_ref().and_then(|d| d.fixed()),
        note: storage.note.clone(),
        version: s.version.fixed(),
        version_dynamic: s.version.command().is_some(),
        download_dynamic: storage
            .download_mb
            .as_ref()
            .is_some_and(|d| d.command().is_some()),
        extracted_dynamic: storage
            .extracted_mb
            .as_ref()
            .is_some_and(|d| d.command().is_some()),
        installed_dynamic: storage
            .installed_mb
            .as_ref()
            .is_some_and(|d| d.command().is_some()),
        needs_confirm: user && s.has_dynamic_values(),
        free_bytes: free_bytes_on_root(),
        installed: rc.is_some(),
        installed_version: rc
            .as_ref()
            .map(|r| r.installed_version.clone())
            .unwrap_or_default(),
        installed_at: rc.as_ref().map_or(0, |r| r.installed_at),
        can_uninstall: rc.is_some() && s.uninstall.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::mpsc;
    use tux_abi::module::ABI_VERSION;
    use tux_abi::{
        BackendKind, Capabilities, DowngradeEntry, Engine, HostApi, RemoveMode, Taxonomy,
        TaxonomyEntry, UpdateEntry,
    };
    use tux_prime_package_manager::{
        BackendUiMeta, EngineOption, LocalPackageInfo, OperationHandle, TaxonomyPackages,
        TaxonomySourceLabels, TxEmitter, Weights,
    };

    struct StubEngine {
        invalidated: Arc<Mutex<usize>>,
    }

    impl PackageEngine for StubEngine {
        fn kind(&self) -> BackendKind {
            BackendKind::Dnf
        }
        fn is_available_on_this_system(&self) -> bool {
            true
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::DNF
        }
        fn available_engines(&self) -> Vec<EngineOption> {
            vec![EngineOption {
                id: "dnf".into(),
                label: "DNF".into(),
                description: String::new(),
                ..Default::default()
            }]
        }
        fn active_engine_id(&self) -> String {
            "dnf".into()
        }
        fn ui_metadata(&self) -> BackendUiMeta {
            BackendUiMeta {
                console_title: "dnf output".into(),
                taxonomy_source_labels: TaxonomySourceLabels::default(),
                ..Default::default()
            }
        }
        fn package_url(&self, _repo: &str, _name: &str) -> String {
            String::new()
        }
        fn invalidate_caches(&self) {
            *lock(&self.invalidated) += 1;
        }
        fn search(&self, query: &str) -> Vec<Package> {
            vec![
                Package {
                    name: "firefox".into(),
                    repo: "fedora".into(),
                    ..Default::default()
                },
                Package {
                    name: format!("dnf-{query}"),
                    repo: "fedora".into(),
                    ..Default::default()
                },
            ]
        }
        fn packages_by_name(&self, names: &[String]) -> Vec<Package> {
            names
                .iter()
                .map(|n| Package {
                    name: n.clone(),
                    repo: "fedora".into(),
                    ..Default::default()
                })
                .collect()
        }
        fn exact(&self, name: &str) -> Package {
            Package {
                name: name.to_string(),
                repo: "fedora".into(),
                ..Default::default()
            }
        }
        fn details(&self, _name: &str) -> PackageDetails {
            PackageDetails::default()
        }
        fn local_package(&self, _path: &str) -> Result<LocalPackageInfo, String> {
            Err("unused".into())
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
            Ok(vec![UpdateEntry {
                name: "dnf-pkg".into(),
                old_version: "1.0".into(),
                new_version: "2.0".into(),
            }])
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
            vec![TaxonomyEntry {
                id: "fedora".into(),
                title: "Fedora".into(),
                ..Default::default()
            }]
        }
        fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages {
            TaxonomyPackages {
                kind,
                id: id.into(),
                title: id.into(),
                subtitle: "2 packages".into(),
                packages: vec![
                    Package {
                        name: "firefox".into(),
                        repo: "fedora".into(),
                        ..Default::default()
                    },
                    Package {
                        name: "dnf-unknown".into(),
                        repo: "fedora".into(),
                        ..Default::default()
                    },
                ],
            }
        }
        fn install(&self, _n: &str, _w: &Weights, _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
        fn install_file(&self, _p: &str, _w: &Weights, _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
        fn remove(&self, _n: &str, _m: RemoveMode, _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
        fn system_upgrade(&self, _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
        fn system_downgrade(&self, _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
        fn downgrade(&self, _p: &[String], _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
    }

    unsafe extern "C" fn capture_publish(ctx: *mut c_void, bytes: *const u8, len: usize) {
        let tx = &*(ctx as *const mpsc::Sender<Message>);
        let slice = std::slice::from_raw_parts(bytes, len);
        if let Ok(msg) = Message::decode(slice) {
            let _ = tx.send(msg);
        }
    }

    unsafe extern "C" fn noop_log(
        _: *mut c_void,
        _: u32,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
    ) {
    }

    fn test_bus() -> (mpsc::Receiver<Message>, Bus) {
        let (tx, rx) = mpsc::channel();
        let leaked: &'static mpsc::Sender<Message> = Box::leak(Box::new(tx));
        let ctx = (leaked as *const mpsc::Sender<Message>)
            .cast::<c_void>()
            .cast_mut();
        let bus = Bus::new(HostApi {
            abi_version: ABI_VERSION,
            log_level: 0,
            ctx,
            publish: capture_publish,
            log: noop_log,
        });
        (rx, bus)
    }

    #[test]
    fn catalog_is_read_on_first_use_not_when_the_module_is_created() {
        let (_rx, bus) = test_bus();
        let engine = Arc::new(StubEngine {
            invalidated: Arc::new(Mutex::new(0usize)),
        });
        let module = SearchModule::with_engine(bus, engine);
        assert!(!module.catalog.is_loaded(), "create() must not touch the disk");
        let _ = module.catalog.is_hidden("htop");
        assert!(module.catalog.is_loaded());
    }

    #[test]
    fn search_module_delegates_strictly_through_package_engine() {
        let (rx, bus) = test_bus();
        let invalidated = Arc::new(Mutex::new(0usize));
        let engine = Arc::new(StubEngine {
            invalidated: invalidated.clone(),
        });
        let module = SearchModule::with_engine(bus, engine);

        module.on_message(Message::EngineChanged {
            engine: Engine::Libalpm,
            engine_id: String::new(),
        });
        // No libalpm/pacman Notice on EngineChanged for non-Arch engine.
        assert!(rx.try_recv().is_err());
        assert_eq!(*lock(&invalidated), 1);

        module.on_message(Message::SearchRequested {
            query: "htop".into(),
        });
        let msg = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        match msg {
            Message::SearchResults { query, packages } => {
                assert_eq!(query, "htop");
                assert!(packages.iter().any(|p| p.name == "firefox"));
                assert!(
                    !packages.iter().any(|p| p.name == "dnf-htop"),
                    "packages absent from dnf/categories.json stay hidden"
                );
            }
            other => panic!("unexpected {other:?}"),
        }

        module.on_message(Message::UpdatesRequested);
        let msg = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        match msg {
            Message::UpdatesReady { updates, error } => {
                assert!(error.is_none());
                assert_eq!(updates.len(), 1);
                assert_eq!(updates[0].name, "dnf-pkg");
            }
            other => panic!("unexpected {other:?}"),
        }

        module.on_message(Message::TaxonomyPackagesRequested {
            kind: TaxonomyKind::Category,
            id: "browsers".into(),
        });
        let msg = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        match msg {
            Message::TaxonomyPackagesReady { packages, .. } => {
                assert!(packages.iter().any(|p| p.name == "firefox"));
                assert!(
                    !packages.iter().any(|p| p.name == "dnf-unknown"),
                    "browse pages use the same catalog filter"
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
