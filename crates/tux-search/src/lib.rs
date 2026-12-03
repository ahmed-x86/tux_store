//! `libtux_search.so` — answers every "what packages are there?" question.
//!
//! Handles: `HomeRequested`, `SearchRequested`, `DetailsRequested`, `ScriptInfoRequested`,
//! `ExactRequested`, `AddonsRequested`, `InstalledRequested`,
//! `UpdatesRequested`, `DowngradeCheckRequested`. Drops its caches on
//! `OperationFinished`.
//! Each request runs on its own short-lived thread so `on_message` never
//! blocks the bus.

mod catalog;
mod normalize;

pub use normalize::normalize_arabic;

use catalog::Catalog;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tux_abi::sync::lock;
use tux_abi::text::is_valid_package_name;
use tux_abi::{
    paths, Backend, BackendKind, Bus, Feature, Message, Module, Package, PackageDetails,
    ScriptInfo, Section, Taxonomy, TaxonomyKind,
};
use tux_pacman::localdb;
use tux_taxonomy::{packages_for, TaxonomyState};

const DETAILS_TTL: Duration = Duration::from_secs(60);
const DETAILS_CACHE_MAX: usize = 32;

pub struct SearchModule {
    bus: Bus,
    /// What this machine can do; every package request checks it first.
    backend: Backend,
    catalog: Arc<Catalog>,
    home_cache: Arc<Mutex<Option<Vec<Section>>>>,
    details_cache: Arc<Mutex<HashMap<String, (Instant, PackageDetails)>>>,
    /// Newest search wins: older ones skip publishing their (stale) results.
    search_gen: Arc<AtomicU64>,
    /// One cache per side-menu section, filled only when that page is opened.
    taxonomy: Arc<Mutex<HashMap<TaxonomyKind, Arc<TaxonomyState>>>>,
    /// The dnf side menu has its own state type (comps groups + rpm index),
    /// so it gets its own cache instead of pretending to be a pacman one.
    dnf_taxonomy: Arc<Mutex<HashMap<TaxonomyKind, Arc<tux_dnf::taxonomy::DnfTaxonomyState>>>>,
}

impl Module for SearchModule {
    fn create(bus: Bus) -> Self {
        let backend = tux_backend::detect();
        SearchModule {
            bus,
            catalog: Arc::new(Catalog::load(paths::data_dir(), backend.kind)),
            backend,
            home_cache: Arc::default(),
            details_cache: Arc::default(),
            search_gen: Arc::default(),
            taxonomy: Arc::default(),
            dnf_taxonomy: Arc::default(),
        }
    }

    fn on_message(&self, msg: Message) {
        match msg {
            Message::EngineChanged { engine } => {
                tux_libalpm::set_active(engine);
                if !tux_libalpm::engine_available(engine) {
                    self.bus.publish(&Message::Notice {
                        text: "libalpm engine is unavailable in this build; using Direct (pacman commands).".into(),
                    });
                }
                *lock(&self.home_cache) = None;
                lock(&self.details_cache).clear();
                lock(&self.taxonomy).clear();
                lock(&self.dnf_taxonomy).clear();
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
            Message::OperationFinished { .. }
            | Message::ScriptEnded { .. }
            | Message::ClearIconCache => {
                *lock(&self.home_cache) = None;
                lock(&self.details_cache).clear();
                lock(&self.taxonomy).clear();
                lock(&self.dnf_taxonomy).clear();
            }
            _ => {}
        }
    }
}

impl SearchModule {
    /// True when the active backend can answer `feature`. Otherwise publish the
    /// typed "unsupported" answer and let the caller stop.
    ///
    /// A recognised-but-unimplemented manager (apt, dnf…) has no package
    /// features, but standalone scripts still work: Search and Home are
    /// answered with the add-on packages only, never with pacman results.
    fn supports(&self, feature: Feature) -> bool {
        if self.backend.supports(feature) {
            return true;
        }
        if self.scripts_only() && matches!(feature, Feature::Search | Feature::Addons) {
            return true;
        }
        self.bus.publish(&Message::Unsupported {
            backend: self.backend.kind,
            feature,
        });
        false
    }

    fn scripts_only(&self) -> bool {
        self.backend.is_addons_only()
    }

    fn is_apt(&self) -> bool {
        self.backend.kind == BackendKind::Apt
    }

    fn is_dnf(&self) -> bool {
        self.backend.kind == BackendKind::Dnf
    }

    fn home(&self) {
        let (bus, catalog, cache) = (self.bus, self.catalog.clone(), self.home_cache.clone());
        let scripts_only = self.scripts_only();
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let cached = lock(&cache).clone();
            let sections = match cached {
                Some(mut secs) => {
                    // Cheap: refresh only the installed flags.
                    let installed = if scripts_only {
                        std::collections::HashSet::new()
                    } else if apt {
                        tux_apt::localdb::installed_names()
                    } else if dnf {
                        tux_dnf::queries::installed_names_set()
                    } else {
                        localdb::installed_names()
                    };
                    for p in secs.iter_mut().flat_map(|s| s.packages.iter_mut()) {
                        p.installed = installed.contains(&p.name);
                    }
                    secs
                }
                None => {
                    let secs = build_home(&catalog, scripts_only);
                    *lock(&cache) = Some(secs.clone());
                    secs
                }
            };
            bus.publish(&Message::HomeReady { sections });
        });
    }

    fn search(&self, query: String) {
        let my_gen = self.search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let (bus, latest, catalog) = (self.bus, self.search_gen.clone(), self.catalog.clone());
        let scripts_only = self.scripts_only();
        let is_apt = self.is_apt();
        let is_dnf = self.is_dnf();
        thread::spawn(move || {
            // Scripts that match come first, then the pacman results. With no
            // package adapter only the scripts are answered.
            let mut packages = catalog.scripts_matching(&query);
            if !scripts_only {
                let found = if is_apt {
                    tux_apt::queries::search(&query)
                } else if is_dnf {
                    tux_dnf::queries::search(&query)
                } else {
                    tux_libalpm::search(&query, tux_pacman::queries::SEARCH_LIMIT)
                };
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
        let (bus, catalog, cache) = (self.bus, self.catalog.clone(), self.details_cache.clone());
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let fresh = lock(&cache)
                .get(&name)
                .filter(|(at, _)| at.elapsed() < DETAILS_TTL)
                .map(|(_, d)| d.clone());
            let details = fresh.unwrap_or_else(|| {
                let d = if apt {
                    tux_apt::queries::details(&name)
                } else if dnf {
                    tux_dnf::queries::details(&name)
                } else {
                    tux_libalpm::details(&name)
                };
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
        let bus = self.bus;
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            bus.publish(&Message::ExactReady {
                package: if apt {
                    tux_apt::queries::exact(&name)
                } else if dnf {
                    tux_dnf::queries::exact(&name)
                } else {
                    tux_libalpm::exact(&name)
                },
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
        let bus = self.bus;
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let (package, details, error, reinstall) = match if apt {
                tux_apt::queries::local_package(&path)
            } else if dnf {
                tux_dnf::queries::local_package(&path)
            } else {
                tux_pacman::queries::local_package(&path)
            } {
                Ok((package, details, reinstall)) => (package, details, None, reinstall),
                Err(error) => {
                    log::warn!("local package file: {error}");
                    (Package::default(), PackageDetails::default(), Some(error), false)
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
            // These are add-ons of *pacman* packages; never ask a manager we
            // cannot use. Scripts are standalone and have no add-on list.
            self.bus.publish(&Message::AddonsReady {
                package,
                packages: Vec::new(),
            });
            return;
        }
        let (bus, catalog) = (self.bus, self.catalog.clone());
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let found = if apt {
                tux_apt::queries::packages_by_name(&names)
            } else if dnf {
                tux_dnf::queries::packages_by_name(&names)
            } else {
                tux_libalpm::packages_by_name(&names)
            };
            let packages = catalog.filter_visible(found);
            bus.publish(&Message::AddonsReady { package, packages });
        });
    }

    fn installed(&self) {
        let (bus, catalog) = (self.bus, self.catalog.clone());
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let found = if apt {
                tux_apt::queries::installed_packages()
            } else if dnf {
                tux_dnf::queries::installed_packages()
            } else {
                tux_libalpm::installed_packages()
            };
            let mut packages = catalog.filter_installed(found);
            packages.extend(catalog.installed_addons());
            bus.publish(&Message::InstalledReady { packages });
        });
    }

    fn updates(&self) {
        let bus = self.bus;
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let msg = if apt {
                match tux_apt::queries::updates() {
                    Ok(updates) => Message::UpdatesReady { updates, error: None },
                    Err(error) => Message::UpdatesReady { updates: Vec::new(), error: Some(error) },
                }
            } else if dnf {
                match tux_dnf::queries::updates() {
                    Ok(updates) => Message::UpdatesReady { updates, error: None },
                    Err(error) => Message::UpdatesReady { updates: Vec::new(), error: Some(error) },
                }
            } else {
            match tux_libalpm::updates() {
                Ok(updates) => Message::UpdatesReady {
                    updates,
                    error: None,
                },
                Err(e) => Message::UpdatesReady {
                    updates: Vec::new(),
                    error: Some(e),
                },
            }
            };
            bus.publish(&msg);
        });
    }

    /// Installed packages that are newer than their sync-repository version.
    /// The UI asks this before a system update and offers the three choices.
    fn downgrades(&self) {
        let bus = self.bus;
        let apt = self.is_apt();
        let dnf = self.is_dnf();
        thread::spawn(move || {
            let msg = if apt {
                match tux_apt::queries::downgrades() {
                    Ok(packages) => Message::DowngradeCheckReady { packages, error: None },
                    Err(error) => Message::DowngradeCheckReady { packages: Vec::new(), error: Some(error) },
                }
            } else if dnf {
                match tux_dnf::queries::downgrades() {
                    Ok(packages) => Message::DowngradeCheckReady { packages, error: None },
                    Err(error) => Message::DowngradeCheckReady { packages: Vec::new(), error: Some(error) },
                }
            } else {
            match tux_libalpm::downgrades() {
                Ok(packages) => Message::DowngradeCheckReady {
                    packages,
                    error: None,
                },
                Err(e) => Message::DowngradeCheckReady {
                    packages: Vec::new(),
                    error: Some(e),
                },
            }
            };
            bus.publish(&msg);
        });
    }

    // ── the side menu: repositories, groups, categories ──

    /// Every section at once; kept for `TaxonomyRequested` callers.
    fn taxonomy(&self) {
        if self.is_apt() {
            let msg = Taxonomy {
                repositories: tux_apt::taxonomy::repository_entries(),
                ..Default::default()
            };
            self.bus.publish(&Message::TaxonomyReady { taxonomy: msg });
            return;
        }
        if self.is_dnf() {
            let (bus, slot) = (self.bus, self.dnf_taxonomy.clone());
            thread::spawn(move || {
                let state = Arc::new(tux_dnf::taxonomy::build());
                {
                    let mut map = lock(&slot);
                    map.insert(TaxonomyKind::Category, state.clone());
                    map.insert(TaxonomyKind::Group, state.clone());
                    map.insert(TaxonomyKind::Repository, state.clone());
                }
                bus.publish(&Message::TaxonomyReady {
                    taxonomy: state.message.clone(),
                });
            });
            return;
        }
        let (bus, slot) = (self.bus, self.taxonomy.clone());
        thread::spawn(move || {
            let state = Arc::new(tux_taxonomy::build());
            {
                let mut map = lock(&slot);
                map.insert(TaxonomyKind::Category, state.clone());
                map.insert(TaxonomyKind::Group, state.clone());
                map.insert(TaxonomyKind::Repository, state.clone());
            }
            bus.publish(&Message::TaxonomyReady {
                taxonomy: state.message.clone(),
            });
        });
    }

    /// Discover just one section (the page the user opened).
    fn taxonomy_section(&self, kind: TaxonomyKind) {
        if self.is_apt() {
            let entries = if kind == TaxonomyKind::Repository {
                tux_apt::taxonomy::repository_entries()
            } else {
                Vec::new()
            };
            self.bus.publish(&Message::TaxonomySectionReady { kind, entries });
            return;
        }
        if self.is_dnf() {
            if let Some(state) = lock(&self.dnf_taxonomy).get(&kind).cloned() {
                self.bus.publish(&Message::TaxonomySectionReady {
                    kind,
                    entries: dnf_section_entries(&state, kind),
                });
                return;
            }
            let (bus, slot) = (self.bus, self.dnf_taxonomy.clone());
            thread::spawn(move || {
                let state = Arc::new(tux_dnf::taxonomy::build_section(kind));
                lock(&slot).insert(kind, state.clone());
                bus.publish(&Message::TaxonomySectionReady {
                    kind,
                    entries: dnf_section_entries(&state, kind),
                });
            });
            return;
        }
        if let Some(state) = lock(&self.taxonomy).get(&kind).cloned() {
            self.bus.publish(&Message::TaxonomySectionReady {
                kind,
                entries: section_entries(&state, kind),
            });
            return;
        }
        let (bus, slot) = (self.bus, self.taxonomy.clone());
        thread::spawn(move || {
            let state = Arc::new(tux_taxonomy::build_section(kind));
            lock(&slot).insert(kind, state.clone());
            bus.publish(&Message::TaxonomySectionReady {
                kind,
                entries: section_entries(&state, kind),
            });
        });
    }

    fn taxonomy_packages(&self, kind: TaxonomyKind, id: String) {
        if self.is_apt() {
            self.bus.publish(&Message::TaxonomyPackagesReady {
                kind,
                id: id.clone(),
                title: id,
                subtitle: String::new(),
                packages: Vec::new(),
            });
            return;
        }
        if self.is_dnf() {
            let cached = lock(&self.dnf_taxonomy).get(&kind).cloned();
            let bus = self.bus;
            match cached {
                Some(state) => {
                    thread::spawn(move || {
                        bus.publish(&tux_dnf::taxonomy::packages_for(&state, kind, &id))
                    });
                }
                None => {
                    let slot = self.dnf_taxonomy.clone();
                    thread::spawn(move || {
                        let state = Arc::new(tux_dnf::taxonomy::build_section(kind));
                        let answer = tux_dnf::taxonomy::packages_for(&state, kind, &id);
                        lock(&slot).insert(kind, state);
                        bus.publish(&answer);
                    });
                }
            }
            return;
        }
        let cached = lock(&self.taxonomy).get(&kind).cloned();
        let bus = self.bus;
        match cached {
            Some(state) => {
                thread::spawn(move || bus.publish(&packages_for(&state, kind, &id)));
            }
            None => {
                let slot = self.taxonomy.clone();
                thread::spawn(move || {
                    let state = Arc::new(tux_taxonomy::build_section(kind));
                    let answer = packages_for(&state, kind, &id);
                    lock(&slot).insert(kind, state);
                    bus.publish(&answer);
                });
            }
        }
    }
}

/// The rows of one section, from a state that may hold only that section.
fn section_entries(state: &TaxonomyState, kind: TaxonomyKind) -> Vec<tux_abi::TaxonomyEntry> {
    match kind {
        TaxonomyKind::Category => state.message.categories.clone(),
        TaxonomyKind::Group => state.message.groups.clone(),
        TaxonomyKind::Repository => state.message.repositories.clone(),
    }
}

/// Same for the dnf state, which is not a pacman `SyncIndex`.
fn dnf_section_entries(
    state: &tux_dnf::taxonomy::DnfTaxonomyState,
    kind: TaxonomyKind,
) -> Vec<tux_abi::TaxonomyEntry> {
    match kind {
        TaxonomyKind::Category => state.message.categories.clone(),
        TaxonomyKind::Group => state.message.groups.clone(),
        TaxonomyKind::Repository => state.message.repositories.clone(),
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

/// One `pacman -Si` for the whole curated list, then split into sections.
/// On a manager with no package adapter only the script shelf is built.
fn build_home(catalog: &Catalog, scripts_only: bool) -> Vec<Section> {
    let mut sections: Vec<Section> = if scripts_only {
        Vec::new()
    } else {
        let all = catalog.all_package_names();
        let by_name: HashMap<String, Package> = match tux_backend::detect().kind {
            BackendKind::Apt => tux_apt::queries::packages_by_name(&all),
            BackendKind::Dnf => tux_dnf::queries::packages_by_name(&all),
            _ => tux_libalpm::packages_by_name(&all),
        }
            .into_iter()
            .map(|p| (p.name.clone(), p))
            .collect();
        catalog
            .sections
            .iter()
            .map(|def| Section {
                id: def.id.clone(),
                title: def.title.clone(),
                packages: def
                    .packages
                    .iter()
                    .filter_map(|n| by_name.get(n).cloned())
                    .collect(),
            })
            .collect()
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
