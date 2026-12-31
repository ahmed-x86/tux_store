//! All UI state lives here, on the UI thread, in one `State` value.
//!
//! * Slint callbacks call `with_state(|st| st.some_method())`.
//! * Messages from the bus arrive on arbitrary threads; [`dispatch`] hops to
//!   the UI thread and calls [`State::handle`].
//!
//! Nothing here blocks: all slow work is a bus request answered later.

use crate::console::ConsoleBuffer;
use crate::convert;
use crate::detailed_log::DetailedLogger;
#[path = "state_log.rs"]
mod state_log;
#[path = "state_flatpak.rs"]
mod state_flatpak;
use state_flatpak::FlatpakUi;
use state_log::{FailedImageMeta, ImageMeta};
use crate::{
    AppView, MainWindow, OpKind, OpPhase, Strings, UiDowngrade, UiEngineOption, UiFeaturedItem,
    UiInstallState, UiPackage, UiPackageDetails, UiScriptInfo, UiScriptOption, UiSecondManager,
    UiSection, UiSettingsNav, UiTaxonomyEntry,
};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel, Weak};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use tux_abi::script::InputRules;
use tux_abi::text::prettify_name;
use tux_abi::{
    Backend, BackendKind, Bus, Cover, DowngradeEntry, Feature, Message, Operation,
    Package, PackageDetails, RemoveMode, ScriptInfo, ScriptValues, ScriptViewData, Section,
    SpecialCase, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
};
use tux_prime_package_manager::{BackendUiMeta, EngineOption};

const FIRST_PAGE: usize = 35;
const PAGE: usize = 20;
const SUGGESTION_COUNT: usize = 8;
/// RAM budget for the process by default; `TUX_MEM_BUDGET_MB` overrides it.
const DEFAULT_MEM_BUDGET_MB: u64 = 50;
/// Hard cap for the icon LRU: at most this many decoded images are held.
const ICON_CACHE_MAX: usize = 300;
/// Absolute cap on retained rows per paged model when a view is left behind.
const MODEL_HARD_CAP: usize = 300;
/// Cap on the Back history stack (oldest entries are dropped).
const HISTORY_CAP: usize = 20;

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub fn install(state: State) {
    STATE.with(|c| *c.borrow_mut() = Some(state));
}

pub fn clear() {
    STATE.with(|c| *c.borrow_mut() = None);
}

/// Run `f` with the UI state. `None` if called off the UI thread, before
/// start-up, or re-entrantly.
pub fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let result = guard.as_mut().map(f);
        result
    })
}

/// Entry point for bus messages (any thread).
pub fn dispatch(msg: Message) {
    let _ = slint::invoke_from_event_loop(move || {
        with_state(|st| st.handle(msg));
    });
}

/// Counters for the lazy-loading system. They make it easy to prove that a
/// screen only loaded what it showed (`TUX_LAZY_STATS=1` prints them on exit).
#[derive(Default)]
struct LazyStats {
    icons_requested: u64,
    icons_loaded: u64,
    packages_materialized: u64,
    screenshots_loaded: u64,
    covers_shown: u64,
    cover_images_loaded: u64,
    taxonomy_sections: u64,
    operations_started: u64,
}

/// Growing window over a list: show a page, reveal more on demand.
#[derive(Default)]
struct Paged {
    all: Vec<Package>,
    cursor: usize,
}

impl Paged {
    fn reset(&mut self, all: Vec<Package>) {
        self.all = all;
        self.cursor = 0;
    }
    fn next(&mut self, n: usize) -> Vec<Package> {
        let end = (self.cursor + n).min(self.all.len());
        let page = self.all[self.cursor..end].to_vec();
        self.cursor = end;
        page
    }
    fn has_more(&self) -> bool {
        self.cursor < self.all.len()
    }
    fn patch_installed(&mut self, name: &str, installed: bool) {
        for p in self.all.iter_mut().filter(|p| p.name == name) {
            p.installed = installed;
        }
    }
    fn patch_update(&mut self, name: &str, update_available: bool) {
        for p in self.all.iter_mut().filter(|p| p.name == name) {
            p.update_available = update_available;
        }
    }
    fn patch_package(&mut self, pkg: &Package) {
        for p in self.all.iter_mut().filter(|p| p.name == pkg.name) {
            p.version = pkg.version.clone();
            p.installed = pkg.installed;
            p.installed_version = pkg.installed_version.clone();
            p.update_available = pkg.update_available;
        }
    }
}

/// Release model rows beyond `keep` (capped at [`MODEL_HARD_CAP`]): the model
/// keeps only its first page, `paged.cursor` is rewound to match, and
/// `paged.all` is untouched so "Show more" continues without gaps.
fn trim_to(paged: &mut Paged, model: &Rc<VecModel<UiPackage>>, keep: usize) {
    let keep = keep.min(MODEL_HARD_CAP);
    if model.row_count() <= keep {
        return;
    }
    let mut kept: Vec<UiPackage> = (0..keep)
        .filter_map(|i| model.row_data(i))
        .collect();
    kept.truncate(keep);
    model.set_vec(kept);
    paged.cursor = keep.min(paged.all.len());
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Resident set size of the whole process in kB, from `/proc/self/status`.
/// `None` on non-Linux systems or when the file is unreadable (the governor
/// then simply never fires).
fn read_rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            let kb = value.trim().trim_end_matches("kB");
            return kb.parse().ok();
        }
    }
    None
}

/// RAM budget for the whole process (MB); `TUX_MEM_BUDGET_MB` overrides the
/// default of 50.
fn mem_budget_mb() -> u64 {
    std::env::var("TUX_MEM_BUDGET_MB")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(DEFAULT_MEM_BUDGET_MB)
        .max(1)
}

/// Icon cache with a hard cap and most-recently-used order.
///
/// `cache` maps an icon name (package name, side-menu icon-theme key, script
/// option id) to its decoded image; `order` keeps the same names in
/// least-recently-used order (front = oldest). The memory governor sheds the
/// oldest entries first, and *never* an icon that is on screen (the visible
/// set is computed by [`State::visible_icon_names`]). Rows of models hold
/// their own copy of the image, so evicting also blanks the rows
/// ([`State::discard_icon`]); cards that scroll back into view re-report their
/// range and the icon is fetched again (a cheap decode from the thumbnail
/// module's disk cache).
#[derive(Default)]
struct IconLru {
    cache: HashMap<String, Image>,
    order: Vec<String>,
}

impl IconLru {
    fn len(&self) -> usize {
        self.cache.len()
    }
    fn get(&self, name: &str) -> Option<&Image> {
        self.cache.get(name)
    }
    fn contains_key(&self, name: &str) -> bool {
        self.cache.contains_key(name)
    }

    /// Mark `name` as just used. A no-op for names that are not cached.
    fn touch(&mut self, name: &str) {
        if !self.cache.contains_key(name) {
            return;
        }
        if let Some(pos) = self.order.iter().position(|n| n == name) {
            self.order.remove(pos);
        }
        self.order.push(name.to_string());
    }

    /// Mark every name in `names` as just used. The grids call this for the
    /// rows on screen (their icons are the ones being drawn).
    fn touch_many(&mut self, names: &[String]) {
        for n in names {
            self.touch(n);
        }
    }

    fn insert(&mut self, name: String, image: Image, protected: &HashSet<String>) {
        if self.cache.len() >= ICON_CACHE_MAX {
            if let Some(victim) = self.oldest_unprotected(protected) {
                self.remove(&victim);
            }
        }
        if self.cache.insert(name.clone(), image).is_some() {
            self.touch(&name);
        } else {
            self.order.push(name);
        }
    }

    fn remove(&mut self, name: &str) -> Option<Image> {
        let image = self.cache.remove(name);
        if image.is_some() {
            if let Some(pos) = self.order.iter().position(|n| n == name) {
                self.order.remove(pos);
            }
        }
        image
    }

    fn clear(&mut self) {
        self.cache.clear();
        self.order.clear();
    }

    /// The oldest cached name that is not in `protected` (`None` when
    /// everything left is protected, or the cache is empty).
    fn oldest_unprotected(&self, protected: &HashSet<String>) -> Option<String> {
        self.order
            .iter()
            .find(|n| !protected.contains(*n) && self.cache.contains_key(*n))
            .cloned()
    }
}

/// Move the next page of `paged` into `model`. Icons are *not* requested here:
/// the grid tells the UI which cards are on screen (see the `*-icons-needed`
/// callbacks).
/// Returns how many cards were materialized (for the lazy stats).
fn push_page(
    paged: &mut Paged,
    model: &VecModel<UiPackage>,
    icons: &IconLru,
    n: usize,
) -> usize {
    let page = paged.next(n);
    let count = page.len();
    for p in page {
        model.push(convert::to_ui(&p, icons.get(&p.name)));
    }
    count
}

fn patch_rows(model: &VecModel<UiPackage>, name: &str, mut patch: impl FnMut(&mut UiPackage)) {
    for i in 0..model.row_count() {
        if let Some(mut row) = model.row_data(i) {
            if row.name.as_str() == name {
                patch(&mut row);
                model.set_row_data(i, row);
            }
        }
    }
}

fn rows(model: &VecModel<UiPackage>) -> Vec<UiPackage> {
    (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .collect()
}

/// Names of the rows in a visible index range (inclusive, clamped).
fn names_in_range(model: &VecModel<UiPackage>, first: i32, last: i32) -> Vec<String> {
    let len = model.row_count();
    if len == 0 {
        return Vec::new();
    }
    let start = first.max(0) as usize;
    let end = (last.max(0) as usize).min(len - 1);
    if start > end {
        return Vec::new();
    }
    (start..=end)
        .filter_map(|i| model.row_data(i))
        .map(|r| r.name.to_string())
        .collect()
}

/// Cover folders that are not package names.
fn cover_package(cover: &str) -> &str {
    match cover {
        "codium" => "vscodium",
        other => other,
    }
}

fn cover_matches(cover_name: &str, pkg_name: &str) -> bool {
    cover_name == pkg_name
        || cover_package(cover_name) == pkg_name
        || match cover_name {
            "codium" => pkg_name == "codium-bin",
            "transmission" => pkg_name == "transmission-gtk" || pkg_name == "transmission-qt",
            _ => false,
        }
}

struct FeaturedSlot {
    images: Vec<String>,
    img_idx: usize,
}

fn accent_for(name: &str) -> i32 {
    name.bytes()
        .fold(7i32, |a, b| a.wrapping_mul(31).wrapping_add(i32::from(b)))
        .rem_euclid(14)
}

/// Which page of the side menu is on screen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BrowseSection {
    Categories,
    Groups,
    Repositories,
}

impl BrowseSection {
    fn from_int(i: i32) -> Self {
        match i {
            1 => BrowseSection::Groups,
            2 => BrowseSection::Repositories,
            _ => BrowseSection::Categories,
        }
    }
    fn kind(self) -> TaxonomyKind {
        match self {
            BrowseSection::Categories => TaxonomyKind::Category,
            BrowseSection::Groups => TaxonomyKind::Group,
            BrowseSection::Repositories => TaxonomyKind::Repository,
        }
    }
    fn title(self) -> &'static str {
        match self {
            BrowseSection::Categories => "Categories",
            BrowseSection::Groups => "Groups",
            BrowseSection::Repositories => "Repositories",
        }
    }
}

/// How well a CLI name matches one taxonomy row. Exact ids win, then exact
/// titles, then prefixes and finally substrings. A collapsed family scores
/// lower than a real group with the same name, so `group gnome` opens the
/// group itself instead of only expanding the GNOME family.
fn taxonomy_match_score(entry: &TaxonomyEntry, needle: &str) -> Option<i32> {
    let needle = needle.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    let id = entry.id.to_ascii_lowercase();
    let title = entry.title.to_ascii_lowercase();
    let score = if id == needle {
        100
    } else if title == needle {
        95
    } else if id.starts_with(&needle) {
        80
    } else if title.starts_with(&needle) {
        75
    } else if id.contains(&needle) {
        60
    } else if title.contains(&needle) {
        55
    } else {
        return None;
    };
    Some(if entry.expandable { score - 20 } else { score })
}

/// Best row for a CLI name: highest score, then the shallowest row.
fn select_taxonomy_entry<'a>(
    entries: &'a [TaxonomyEntry],
    target: &str,
) -> Option<&'a TaxonomyEntry> {
    let mut best: Option<(i32, &TaxonomyEntry)> = None;
    for entry in entries {
        let Some(score) = taxonomy_match_score(entry, target) else {
            continue;
        };
        let better = match best {
            None => true,
            Some((best_score, best_entry)) => {
                score > best_score || (score == best_score && entry.depth < best_entry.depth)
            }
        };
        if better {
            best = Some((score, entry));
        }
    }
    best.map(|(_, entry)| entry)
}

/// The entry whose packages are open inside the browse page.
type BrowseTarget = (TaxonomyKind, String);

pub struct State {
    ui: Weak<MainWindow>,
    bus: Bus,
    /// Package-manager sub-engine selected in Settings (when supported).
    active_engine_id: String,
    engine_options: Vec<EngineOption>,
    ui_meta: BackendUiMeta,
    /// What this machine can actually do; read-only for the UI.
    backend: Backend,
    /// Small notes (invalid override, missing engine, detected manager
    /// without a package adapter). Logged, never drawn as a banner.
    notices: Vec<String>,
    /// Secondary package managers compiled into this build (Settings section).
    second_managers: Vec<UiSecondManager>,
    /// Navigation cards of their settings pages, with every condition already
    /// evaluated for this machine (see [`crate::settings_nav`]).
    second_nav: Vec<crate::settings_nav::ResolvedEntry>,
    /// Flatpak page / settings state.
    flatpak: FlatpakUi,

    icons: IconLru,
    icon_requested: HashSet<String>,
    /// Row ranges the grids reported as on screen (keyed by the view, see
    /// [`State::active_grid`]). Icons of these rows are never evicted.
    visible_ranges: HashMap<&'static str, (i32, i32)>,
    /// Same, for the Home shelves (keyed by shelf index).
    home_shelf_ranges: HashMap<usize, (i32, i32)>,
    /// Icon-theme keys of the side-menu rows shown (their pictures are
    /// cached under the icon name, not a package name).
    browse_visible_icon_keys: HashSet<String>,
    /// Icon-theme keys requested by the script screen on display.
    script_visible_icon_keys: HashSet<String>,

    sections: Rc<VecModel<UiSection>>,
    section_models: Vec<Rc<VecModel<UiPackage>>>,

    search: Rc<VecModel<UiPackage>>,
    search_paged: Paged,
    search_query: String,
    /// Primary-manager results for the current search.
    search_primary: Vec<Package>,
    /// Flatpak results for the current search.
    search_flatpak: Vec<Package>,
    /// Search source filters (check boxes): primary manager and/or Flatpak.
    search_source_pkg: bool,
    search_source_flatpak: bool,

    installed: Rc<VecModel<UiPackage>>,
    installed_all: Vec<Package>,
    installed_paged: Paged,
    installed_filter: String,
    /// 0 All · 1 Add-ons · 2 Non add-ons (Installed tab chips).
    installed_type_filter: i32,

    addons: Rc<VecModel<UiPackage>>,
    suggestions: Rc<VecModel<UiPackage>>,
    /// Screenshots of the package on display (the slider on its page).
    screenshots: Rc<VecModel<Image>>,
    updates: Rc<VecModel<UiPackage>>,

    // ── smart downgrade dialog ──
    /// A `DowngradeCheckRequested` is in flight; clicking Update all again
    /// must not start a second check.
    downgrade_check_pending: bool,
    downgrade_rows: Rc<VecModel<UiDowngrade>>,
    /// Index-aligned with `downgrade_rows`; kept in Rust so the selected
    /// package names can be published without reading Slint back.
    downgrade_checked: Vec<bool>,

    covers: Vec<Cover>,
    cover_idx: usize,
    featured: Rc<VecModel<UiFeaturedItem>>,
    featured_packages: Vec<Package>,
    featured_slots: Vec<FeaturedSlot>,
    cover_image_cache: HashMap<String, Image>,

    current: Option<Package>,
    /// Exact rows requested to refresh the page already on screen (as opposed
    /// to a CLI / cover lookup, whose answer opens the page). An answer for a
    /// page that was left in the meantime is dropped instead of reopening it.
    page_exact_requests: HashSet<String>,
    history: Vec<Package>,
    /// Pages left with Back; "Forward" returns to them (cleared by any new navigation).
    forward: Vec<Package>,
    /// Where Back goes when the package history is empty (the side-menu page,
    /// when the package was opened from there).
    return_view: Option<AppView>,
    last_details: PackageDetails,
    /// Canonical path of the local package file on the details page, if any.
    local_file: Option<String>,
    /// CLI deep link: once this package's page is open, continue to its
    /// add-ons list (`-open-page package-addons NAME`).
    pending_addons: Option<String>,

    // ── side menu ──
    /// Each section is fetched only when its page is opened.
    taxonomy_sections: HashMap<TaxonomyKind, Vec<TaxonomyEntry>>,
    taxonomy_pending: HashSet<TaxonomyKind>,
    browse_section: BrowseSection,
    /// Every row of the current section, families included (members are hidden
    /// until their family is expanded).
    browse_all: Vec<TaxonomyEntry>,
    expanded: HashSet<String>,
    browse_entries: Rc<VecModel<UiTaxonomyEntry>>,
    browse_open: Option<BrowseTarget>,
    browse_packages: Rc<VecModel<UiPackage>>,
    browse_all_packages: Vec<Package>,
    browse_pkg_filter: i32,
    browse_pkg_type_filter: i32,
    browse_paged: Paged,
    /// CLI deep link: a Categories / Groups / Repositories row to open once
    /// that section's taxonomy arrives.
    pending_browse: Option<(BrowseSection, String)>,

    console: ConsoleBuffer,
    console_dirty: bool,

    /// Interactive script: `seq` of the screen on display, and whether one is
    /// running at all (blocks pacman transactions and a second script).
    script_seq: u64,
    script_running: bool,
    /// The add-on package page on display: facts, computed values, status.
    script_page: Option<ScriptPage>,
    /// Options of the script screen on display (to tick boxes / add pictures).
    script_options: Option<Rc<VecModel<UiScriptOption>>>,
    /// Rules of the text box on display (`text_input` / `path_picker`): the
    /// UI validates with them while typing, the engine re-checks on Continue.
    script_input_rules: Option<InputRules>,
    /// That field has a `validate` command whose verdict on the *current*
    /// text gates Continue, and whether it has accepted the current text.
    script_input_has_validate: bool,
    script_input_verified: bool,
    /// Title of that screen (the file dialog's title); a dialog is open now.
    script_input_title: String,
    script_picking: bool,

    /// Counters for `TUX_LAZY_STATS`; no behavioural effect.
    stats: LazyStats,
    /// RSS (kB) at the first governor tick; the budget is growth above it.
    mem_baseline_kb: u64,

    // ── detailed diagnostic log ──
    pub(crate) detailed_logger: DetailedLogger,
    pub(crate) started_at: std::time::Instant,
    pub(crate) icon_meta: HashMap<String, ImageMeta>,
    pub(crate) icon_request_times: HashMap<String, std::time::Instant>,
    pub(crate) failed_images: Vec<FailedImageMeta>,
    pub(crate) screenshot_paths: Vec<String>,
    pub(crate) page_stack: Vec<String>,
    pub(crate) last_observed_page: String,
    pub(crate) recent_user_actions: Vec<String>,
    pub(crate) recent_errors: Vec<String>,
    pub(crate) recent_mem_evictions: u64,
    pub(crate) recent_low_mem_warnings: u64,
}

impl Drop for State {
    fn drop(&mut self) {
        if std::env::var_os("TUX_LAZY_STATS").is_none() {
            return;
        }
        let s = &self.stats;
        log::info!(
            "[lazy] icons {}/{} loaded/requested · {} packages materialized · {} screenshots · \
             {} covers shown ({} remote picture sets) · {} taxonomy sections · {} operations",
            s.icons_loaded,
            s.icons_requested,
            s.packages_materialized,
            s.screenshots_loaded,
            s.covers_shown,
            s.cover_images_loaded,
            s.taxonomy_sections,
            s.operations_started,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ValuesState {
    /// Nothing to compute (or already written in the JSON).
    Static,
    Calculating,
    NeedsConfirm,
    Done,
}

/// The newer version of an add-on page, when the page knows one: the written
/// `version`, or the value its command computed. `None` keeps the button on
/// "Run again" (nothing newer, not installed, or not computed yet).
fn update_version(info: &ScriptInfo, values: &ScriptValues, state: ValuesState) -> Option<String> {
    if !info.installed || info.installed_version.trim().is_empty() {
        return None;
    }
    let latest = if info.version_dynamic {
        if state != ValuesState::Done {
            return None;
        }
        values.version.clone()?
    } else {
        let v = info.version.trim();
        if v.is_empty() {
            return None;
        }
        v.to_string()
    };
    tux_abi::text::is_newer_version(&info.installed_version, &latest).then_some(latest)
}

struct ScriptPage {
    id: String,
    info: ScriptInfo,
    values: ScriptValues,
    state: ValuesState,
}

impl State {
    pub fn new(ui: Weak<MainWindow>, bus: Bus) -> Self {
        let (detected_engine, mut notices) = tux_prime_package_manager::detect_engine_with_notice();
        let backend = Backend::new(detected_engine.kind());
        let engine_options = tux_prime_package_manager::family_engine_options(
            detected_engine.kind(),
            detected_engine.available_engines(),
        );
        let mut active_engine_id = detected_engine.active_engine_id();
        let cfg = crate::config::load();
        if let Some(saved) = cfg.engine {
            if engine_options.iter().any(|opt| opt.id == saved) {
                if let Some(notice) = detected_engine.set_engine_by_id(&saved) {
                    notices.push(notice);
                }
                active_engine_id = detected_engine.active_engine_id();
            } else if let Some(notice) = detected_engine.unavailable_engine_notice(&saved) {
                notices.push(notice);
            }
        }
        let detailed_logger = DetailedLogger::new(cfg.detailed_log);
        let ui_meta = detected_engine.ui_metadata();
        let manager_infos = tux_prime_package_manager::second_package_manager_infos();
        let second_managers = manager_infos
            .iter()
            .map(|m| UiSecondManager {
                id: m.id.as_str().into(),
                label: m.label.as_str().into(),
                description: m.description.as_str().into(),
            })
            .collect();
        let manager_ids: Vec<String> = manager_infos.iter().map(|m| m.id.clone()).collect();
        let second_nav = crate::settings_nav::resolve_entries(detected_engine.kind(), &manager_ids);
        State {
            ui,
            bus,
            active_engine_id,
            engine_options,
            ui_meta,
            backend,
            notices,
            second_managers,
            second_nav,
            flatpak: FlatpakUi::new(),
            icons: IconLru::default(),
            icon_requested: HashSet::new(),
            visible_ranges: HashMap::new(),
            home_shelf_ranges: HashMap::new(),
            browse_visible_icon_keys: HashSet::new(),
            script_visible_icon_keys: HashSet::new(),
            sections: Rc::new(VecModel::default()),
            section_models: Vec::new(),
            search: Rc::new(VecModel::default()),
            search_paged: Paged::default(),
            search_query: String::new(),
            search_primary: Vec::new(),
            search_flatpak: Vec::new(),
            search_source_pkg: true,
            search_source_flatpak: true,
            installed: Rc::new(VecModel::default()),
            installed_all: Vec::new(),
            installed_paged: Paged::default(),
            installed_filter: String::new(),
            installed_type_filter: 0,
            addons: Rc::new(VecModel::default()),
            suggestions: Rc::new(VecModel::default()),
            screenshots: Rc::new(VecModel::default()),
            updates: Rc::new(VecModel::default()),
            downgrade_check_pending: false,
            downgrade_rows: Rc::new(VecModel::default()),
            downgrade_checked: Vec::new(),
            covers: Vec::new(),
            cover_idx: 0,
            featured: Rc::new(VecModel::default()),
            featured_packages: Vec::new(),
            featured_slots: Vec::new(),
            cover_image_cache: HashMap::new(),
            current: None,
            page_exact_requests: HashSet::new(),
            history: Vec::new(),
            forward: Vec::new(),
            return_view: None,
            last_details: PackageDetails::default(),
            local_file: None,
            pending_addons: None,
            taxonomy_sections: HashMap::new(),
            taxonomy_pending: HashSet::new(),
            browse_section: BrowseSection::Categories,
            browse_all: Vec::new(),
            expanded: HashSet::new(),
            browse_entries: Rc::new(VecModel::default()),
            browse_open: None,
            browse_packages: Rc::new(VecModel::default()),
            browse_all_packages: Vec::new(),
            browse_pkg_filter: 0,
            browse_pkg_type_filter: 0,
            browse_paged: Paged::default(),
            pending_browse: None,
            console: ConsoleBuffer::default(),
            console_dirty: false,
            script_seq: 0,
            script_running: false,
            script_page: None,
            script_options: None,
            script_input_rules: None,
            script_input_has_validate: false,
            script_input_verified: false,
            script_input_title: String::new(),
            script_picking: false,
            stats: LazyStats::default(),
            mem_baseline_kb: 0,
            detailed_logger,
            started_at: std::time::Instant::now(),
            icon_meta: HashMap::new(),
            icon_request_times: HashMap::new(),
            failed_images: Vec::new(),
            screenshot_paths: Vec::new(),
            page_stack: vec!["HomeTab".to_string()],
            last_observed_page: "HomeTab".to_string(),
            recent_user_actions: Vec::new(),
            recent_errors: Vec::new(),
            recent_mem_evictions: 0,
            recent_low_mem_warnings: 0,
        }
    }

    /// Hand the list models to the window (once).
    pub fn bind(&self, ui: &MainWindow) {
        ui.set_featured(ModelRc::from(self.featured.clone()));
        ui.set_sections(ModelRc::from(self.sections.clone()));
        ui.set_search_results(ModelRc::from(self.search.clone()));
        ui.set_installed(ModelRc::from(self.installed.clone()));
        ui.set_addons_packages(ModelRc::from(self.addons.clone()));
        ui.set_current_suggestions(ModelRc::from(self.suggestions.clone()));
        ui.set_current_screenshots(ModelRc::from(self.screenshots.clone()));
        ui.set_updates(ModelRc::from(self.updates.clone()));
        ui.set_downgrade_packages(ModelRc::from(self.downgrade_rows.clone()));
        ui.set_browse_entries(ModelRc::from(self.browse_entries.clone()));
        ui.set_browse_packages(ModelRc::from(self.browse_packages.clone()));
        self.apply_backend(ui);
        for notice in &self.notices {
            log::info!("[ui] {notice}");
        }
        ui.set_second_managers(ModelRc::from(Rc::new(VecModel::from(
            self.second_managers.clone(),
        ))));
        ui.set_second_nav_entries(self.nav_model());
        self.flatpak_bind(ui);
        ui.set_engine(self.active_engine_id.as_str().into());
        let opts: Vec<UiEngineOption> = self
            .engine_options
            .iter()
            .map(|o| UiEngineOption {
                id: o.id.as_str().into(),
                label: o.label.as_str().into(),
                description: o.description.as_str().into(),
            })
            .collect();
        ui.set_engine_options(ModelRc::from(Rc::new(VecModel::from(opts))));
        ui.set_required_modules(self.ui_meta.required_modules_hint.as_str().into());
        let strings = ui.global::<Strings>();
        strings.set_console_title(self.ui_meta.console_title.as_str().into());
        strings.set_no_install_plan(self.ui_meta.no_plan_message.as_str().into());
        strings.set_meta_remove_note(self.ui_meta.meta_remove_hint.as_str().into());
        self.apply_detailed_log_ui(ui);
    }

    /// Show one more short note. Duplicates are ignored (several modules
    /// report the same engine fallback on start-up).
    fn push_notice(&mut self, text: String) {
        if self.notices.contains(&text) {
            return;
        }
        self.notices.push(text.clone());
        log::info!("[ui] {text}");
    }

    /// Tell Slint what the active manager can do. The UI only reads this; it
    /// never asks pacman itself.
    fn apply_backend(&self, ui: &MainWindow) {
        ui.set_backend_supported(self.backend.is_supported());
        ui.set_backend_message(self.backend.unsupported_message().into());
        ui.set_can_install(self.backend.capabilities.install);
        ui.set_can_remove(self.backend.capabilities.remove);
        ui.set_can_update(self.backend.capabilities.updates && self.backend.capabilities.system_upgrade);
        ui.set_engine_enabled(self.backend.supports(Feature::Details));
    }

    // ───────────────────────── bus → UI ─────────────────────────

    pub fn handle(&mut self, msg: Message) {
        match msg {
            Message::Notice { text } => self.push_notice(text),
            Message::HomeReady { sections } => self.on_home(sections),
            Message::SearchResults { query, packages } => self.on_search_results(query, packages),
            Message::DetailsReady {
                name,
                details,
                special,
            } => self.on_details(name, details, special),
            Message::ExactReady { package } => self.on_exact(package),
            Message::LocalPackageReady {
                path,
                package,
                details,
                error,
                reinstall,
            } => self.on_local_package(path, package, details, error, reinstall),
            Message::ScreenshotsReady { name, images } => self.on_screenshots(name, images),
            Message::AddonsReady { package, packages } => self.on_addons(package, packages),
            Message::InstalledReady { packages } => {
                self.installed_all = packages;
                self.apply_installed_filter();
            }
            Message::UpdatesReady { updates, error } => self.on_updates(updates, error),
            Message::DowngradeCheckReady { packages, error } => {
                self.on_downgrade_check(packages, error)
            }
            Message::TaxonomyReady { taxonomy } => self.on_taxonomy(taxonomy),
            Message::TaxonomySectionReady { kind, entries } => {
                self.on_taxonomy_section(kind, entries)
            }
            Message::TaxonomyPackagesReady {
                kind,
                id,
                title,
                subtitle,
                packages,
            } => {
                self.on_taxonomy_packages(kind, id, title, subtitle, packages);
            }
            Message::CoversReady { covers } => {
                // Stay on the cover that is showing when the list is refreshed.
                let showing = self.covers.get(self.cover_idx).map(|c| c.name.clone());
                self.covers = covers;
                let kept = showing.and_then(|n| self.covers.iter().position(|c| c.name == n));
                self.cover_idx = match kept {
                    Some(i) => i,
                    None => {
                        // Prefer a cover whose pictures are already on disk.
                        let ready: Vec<usize> = self
                            .covers
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| !c.images.is_empty())
                            .map(|(i, _)| i)
                            .collect();
                        if ready.is_empty() {
                            0
                        } else {
                            ready[fastrand::usize(..ready.len())]
                        }
                    }
                };
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_cover_count(self.covers.len() as i32);
                }
                self.show_cover();
                self.rebuild_featured();
            }
            Message::CoverImagesReady { name, images } => self.on_cover_images(name, images),
            Message::IconReady { name, path } => self.on_icon(name, path),
            Message::IconFailed { name } => self.on_icon_failed(name),
            Message::IconCacheCleared { removed } => {
                self.reload_icons();
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_cache_status(format!("Cleared {removed} cached files").into());
                }
            }
            Message::OperationStarted { .. } => {
                self.console.clear();
                self.console_dirty = true;
            }
            Message::OperationOutput { text } => {
                self.console.push(&text);
                self.console_dirty = true;
            }
            Message::OperationProgress { fraction } => {
                self.patch_install(|s| {
                    if s.phase == OpPhase::Running {
                        s.progress = fraction as f32;
                    }
                });
            }
            Message::OperationFinished { op, success, .. } => self.on_finished(op, success),
            Message::ScriptInfoReady { id, info } => self.on_script_info(id, info),
            Message::ScriptValuesReady { id, values } => self.on_script_values(id, values),
            Message::ScriptView { view } => self.on_script_view(view),
            Message::ScriptOutput { text } => {
                self.console.push(&text);
                self.console_dirty = true;
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_script_has_output(true);
                }
            }
            Message::ScriptProgress { fraction, label } => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_script_progress(fraction as f32);
                    ui.set_script_progress_label(label.as_str().into());
                }
            }
            Message::ScriptEnded { success, .. } => self.on_script_ended(success),
            Message::Unsupported { backend, feature } => self.on_unsupported(backend, feature),
            msg @ (Message::SecondStatusReady { .. }
            | Message::SecondDiscoverReady { .. }
            | Message::SecondSearchReady { .. }
            | Message::SecondInstalledReady { .. }
            | Message::SecondUpdatesReady { .. }
            | Message::SecondRemotesReady { .. }
            | Message::SecondDetailsReady { .. }
            | Message::SecondOperationStarted { .. }
            | Message::SecondOperationOutput { .. }
            | Message::SecondOperationFinished { .. }
            | Message::SecondLaunchFinished { .. }) => self.handle_second(msg),
            _ => {}
        }
    }

    fn on_home(&mut self, mut sections: Vec<Section>) {
        if let Some(pos) = sections.iter().position(|s| s.id == "featured") {
            self.featured_packages = sections.remove(pos).packages;
        }
        let mut ui_sections = Vec::with_capacity(sections.len());
        let mut models = Vec::with_capacity(sections.len());
        for s in &sections {
            self.stats.packages_materialized += s.packages.len() as u64;
            let rows: Vec<UiPackage> = s
                .packages
                .iter()
                .map(|p| convert::to_ui(p, self.icons.get(&p.name)))
                .collect();
            let model = Rc::new(VecModel::from(rows));
            ui_sections.push(UiSection {
                title: s.title.as_str().into(),
                packages: ModelRc::from(model.clone()),
            });
            models.push(model);
        }
        self.section_models = models;
        self.sections.set_vec(ui_sections);
        self.rebuild_featured();
        // No icons and no screenshots are requested here: the shelves ask for
        // the icons of the cards they actually show, and a package page asks
        // for its screenshots when it is opened.
    }

    /// The Home shelves on screen ask for the icons of their visible cards.
    pub fn home_icons_needed(&mut self, row: i32, first: i32, last: i32) {
        let Some(model) = self.section_models.get(row.max(0) as usize) else {
            return;
        };
        self.home_shelf_ranges.insert(row.max(0) as usize, (first.max(0), last.max(0)));
        let names = names_in_range(model, first, last);
        self.icons.touch_many(&names);
        self.request_icons(names);
    }

    fn on_search_results(&mut self, query: String, packages: Vec<Package>) {
        if query != self.search_query {
            return; // a newer query is already on its way
        }
        self.search_primary = packages;
        self.apply_search_results();
    }

    /// Combine primary and Flatpak results according to the source check boxes.
    pub fn apply_search_results(&mut self) {
        let mut list = Vec::new();
        if self.search_source_pkg {
            list.extend(self.search_primary.iter().cloned());
        }
        if self.search_source_flatpak {
            list.extend(self.search_flatpak.iter().cloned());
        }
        self.search_paged.reset(list);
        self.search.set_vec(Vec::new());
        self.stats.packages_materialized += push_page(
            &mut self.search_paged,
            &self.search,
            &self.icons,
            FIRST_PAGE,
        ) as u64;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_search_busy(false);
            ui.set_has_more_results(self.search_paged.has_more());
        }
    }

    pub fn set_search_source_pkg(&mut self, on: bool) {
        self.search_source_pkg = on;
        self.apply_search_results();
    }

    pub fn set_search_source_flatpak(&mut self, on: bool) {
        self.search_source_flatpak = on;
        if on {
            let q = self.search_query.trim().to_string();
            if !q.is_empty() && self.flatpak.enabled {
                self.flatpak.search_generation += 1;
                self.bus.publish(&Message::SecondSearchRequested {
                    manager: "flatpak".into(),
                    query: q,
                    generation: self.flatpak.search_generation,
                    remote: None,
                    scope: None,
                });
            }
        }
        self.apply_search_results();
    }

    fn on_details(&mut self, name: String, details: PackageDetails, special: Option<SpecialCase>) {
        if self.current.as_ref().map(|c| c.name.as_str()) != Some(name.as_str()) {
            return; // user already navigated elsewhere
        }
        if let Some(ui) = self.ui.upgrade() {
            let installed = self.current.as_ref().is_some_and(|p| p.installed);
            ui.set_current_details(convert::details(&details, installed));
            ui.set_current_special_case(convert::special(special));
        }
        self.last_details = details;
        self.apply_pending_addons(&name);
    }

    /// The engine's exact row for the open page. While the same package is on
    /// screen, refresh its display data in place; otherwise this was a CLI /
    /// cover lookup and opens the page — unless the answer belongs to a page
    /// the user has already left.
    fn on_exact(&mut self, package: Package) {
        let page_refresh = self.page_exact_requests.remove(&package.name);
        let same = self
            .current
            .as_ref()
            .is_some_and(|c| c.name == package.name);
        let in_package_view = self
            .ui
            .upgrade()
            .is_some_and(|ui| matches!(ui.get_view(), AppView::Details | AppView::Addons));
        let name = package.name.clone();
        if same && in_package_view {
            self.apply_backend_package(&package);
        } else if !page_refresh {
            self.open_package(package, false);
        }
        // The add-ons list only needs the package page to be the current one;
        // DetailsReady may arrive before or after this answer.
        self.apply_pending_addons(&name);
    }

    /// Metadata of the local file arrived. A placeholder page was shown while
    /// the read-only `pacman -Qip` request was in flight.
    fn on_local_package(
        &mut self,
        path: String,
        package: Package,
        details: PackageDetails,
        error: Option<String>,
        reinstall: bool,
    ) {
        if self.local_file.as_deref() != Some(path.as_str())
            || self.current.as_ref().is_none_or(|p| p.repo != "local")
        {
            return; // navigated elsewhere, or another file was opened
        }
        if let Some(error) = error {
            self.set_local_error(error);
            return;
        }
        let package_installed = package.installed;
        self.open_package(package, true);
        self.last_details = details.clone();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_current_details(convert::details(&details, package_installed));
            ui.set_local_install_label(if reinstall { "Reinstall".into() } else { "Install".into() });
            ui.set_local_error("".into());
        }
    }

    /// Screenshots arrive as complete lists (possibly several times while a
    /// Flathub download is running); the slider is simply replaced.
    fn on_screenshots(&mut self, name: String, images: Vec<String>) {
        if self.current.as_ref().map(|c| c.name.as_str()) != Some(name.as_str()) {
            return; // user already navigated elsewhere
        }
        let mut paths = Vec::with_capacity(images.len());
        let mut loaded = Vec::with_capacity(images.len());
        for p in &images {
            if let Ok(img) = Image::load_from_path(Path::new(p)) {
                paths.push(p.clone());
                loaded.push(img);
            } else {
                self.record_failed_image(p.clone(), p.clone(), "Screenshot decode failed".into(), "DetailsView > ScreenshotGallery".into());
            }
        }
        self.stats.screenshots_loaded += loaded.len() as u64;
        self.screenshot_paths = paths;
        self.screenshots.set_vec(loaded);
    }

    fn on_addons(&mut self, package: String, packages: Vec<Package>) {
        if self.current.as_ref().map(|c| c.name.as_str()) != Some(package.as_str()) {
            return;
        }
        let rows: Vec<UiPackage> = packages
            .iter()
            .map(|p| convert::to_ui(p, self.icons.get(&p.name)))
            .collect();
        self.stats.packages_materialized += rows.len() as u64;
        self.addons.set_vec(rows);
    }

    /// The remote pictures of one cover arrived (only ever for a cover that
    /// was on screen). Merge them and refresh the banner if it still shows it.
    fn on_cover_images(&mut self, name: String, images: Vec<String>) {
        if images.is_empty() {
            return;
        }
        self.stats.cover_images_loaded += images.len() as u64;
        if let Some(cover) = self.covers.iter_mut().find(|c| c.name == name) {
            cover.images = images;
        } else {
            self.covers.push(Cover {
                name: name.clone(),
                images,
            });
        }
        if self
            .covers
            .get(self.cover_idx)
            .is_some_and(|c| c.name == name)
        {
            self.show_cover();
        }
    }

    fn on_updates(&mut self, updates: Vec<UpdateEntry>, error: Option<String>) {
        // Updates travel as ordinary package cards so they reuse the same grid,
        // icons and navigation as Home / Installed. The backend's old version
        // becomes `installed-version`, the offered version becomes `version`.
        let rows: Vec<UiPackage> = updates
            .iter()
            .map(|u| {
                let known = self
                    .installed_all
                    .iter()
                    .chain(self.browse_all_packages.iter())
                    .find(|p| p.name == u.name);
                let mut pkg = Package {
                    name: u.name.clone(),
                    repo: known.map(|p| p.repo.clone()).unwrap_or_default(),
                    version: u.new_version.clone(),
                    description: known.map(|p| p.description.clone()).unwrap_or_default(),
                    installed: true,
                    ..Default::default()
                };
                pkg.set_installed_version(u.old_version.clone(), true);
                convert::to_ui(&pkg, self.icons.get(&u.name))
            })
            .collect();
        self.updates.set_vec(rows);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_updates_loading(false);
            ui.set_updates_status(error.unwrap_or_default().into());
        }
    }

    /// A module answered that the active backend cannot serve a request. Clear
    /// whatever spinner that request started and show the reason.
    fn on_unsupported(&mut self, backend: BackendKind, feature: Feature) {
        let message = Backend::new(backend).feature_message(feature);
        log::warn!("{message}");
        match feature {
            Feature::Search => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_search_busy(false);
                    ui.set_has_more_results(false);
                }
            }
            Feature::Details => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_current_details(UiPackageDetails {
                        is_loading: false,
                        ..Default::default()
                    });
                }
            }
            Feature::Updates | Feature::SystemUpgrade | Feature::Downgrade => {
                self.downgrade_check_pending = false;
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_updates_loading(false);
                    ui.set_updates_status(message.into());
                }
            }
            Feature::InstalledList => {
                self.installed_all.clear();
                self.installed_paged.reset(Vec::new());
                self.installed.set_vec(Vec::new());
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_installed_loading(false);
                    ui.set_installed_total(0);
                    ui.set_installed_has_more(false);
                }
            }
            Feature::Categories | Feature::TaxonomyGroups | Feature::TaxonomyRepositories => {
                self.browse_all.clear();
                self.browse_entries.set_vec(Vec::new());
                self.browse_packages.set_vec(Vec::new());
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_browse_loading(false);
                    ui.set_browse_status(message.into());
                }
            }
            Feature::Addons => {
                self.addons.set_vec(Vec::new());
            }
            Feature::Install | Feature::Remove => {
                self.console.push(&format!("{message}\n"));
                self.console_dirty = true;
            }
        }
    }

    /// Result of the pre-update check: no candidates → continue with the
    /// normal `-Syu`; otherwise show the dialog and wait for the user.
    fn on_downgrade_check(&mut self, packages: Vec<DowngradeEntry>, error: Option<String>) {
        self.downgrade_check_pending = false;
        if error.is_none() && packages.is_empty() {
            self.run_system_change(Message::SystemUpgradeRequested);
            return;
        }
        if let Some(error) = error {
            // Detection is best-effort: a failure must not block updates.
            log::warn!("downgrade check failed: {error}");
            if let Some(ui) = self.ui.upgrade() {
                ui.set_updates_status(error.into());
            }
            self.run_system_change(Message::SystemUpgradeRequested);
            return;
        }

        self.downgrade_checked = vec![true; packages.len()];
        self.downgrade_rows.set_vec(
            packages
                .iter()
                .map(|d| convert::downgrade(d, true))
                .collect::<Vec<_>>(),
        );
        if let Some(ui) = self.ui.upgrade() {
            ui.set_updates_status("".into());
            ui.set_downgrade_selected_count(packages.len() as i32);
            ui.set_downgrade_selecting(false);
            ui.set_downgrade_open(true);
        }
    }

    // ───────────────────────── side menu ─────────────────────────

    fn on_taxonomy(&mut self, taxonomy: Taxonomy) {
        self.stats.taxonomy_sections += 3;
        self.taxonomy_sections
            .insert(TaxonomyKind::Category, taxonomy.categories);
        self.taxonomy_sections
            .insert(TaxonomyKind::Group, taxonomy.groups);
        self.taxonomy_sections
            .insert(TaxonomyKind::Repository, taxonomy.repositories);
        self.taxonomy_pending.clear();
        if self
            .ui
            .upgrade()
            .is_some_and(|ui| ui.get_view() == AppView::Browse)
        {
            self.rebuild_browse();
            // The counts may have changed (install / remove): refresh the open list.
            if let Some((kind, id)) = self.browse_open.clone() {
                self.bus
                    .publish(&Message::TaxonomyPackagesRequested { kind, id });
            }
        }
    }

    fn on_taxonomy_section(&mut self, kind: TaxonomyKind, entries: Vec<TaxonomyEntry>) {
        self.stats.taxonomy_sections += 1;
        self.taxonomy_sections.insert(kind, entries);
        self.taxonomy_pending.remove(&kind);
        if self.browse_section.kind() == kind
            && self
                .ui
                .upgrade()
                .is_some_and(|ui| ui.get_view() == AppView::Browse)
        {
            self.rebuild_browse();
        }
    }

    fn on_taxonomy_packages(
        &mut self,
        kind: TaxonomyKind,
        id: String,
        title: String,
        subtitle: String,
        packages: Vec<Package>,
    ) {
        if !self
            .browse_open
            .as_ref()
            .is_some_and(|(k, i)| *k == kind && *i == id)
        {
            return; // the user already opened something else
        }
        self.browse_all_packages = packages;
        self.browse_pkg_filter = 0;
        self.browse_pkg_type_filter = 0;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_browse_pkg_filter(0);
            ui.set_browse_pkg_type_filter(0);
            ui.set_browse_loading(false);
            ui.set_browse_entry_title(title.as_str().into());
            ui.set_browse_entry_subtitle(subtitle.as_str().into());
        }
        self.apply_browse_pkg_filter();
    }

    pub fn set_browse_pkg_filter(&mut self, filter: i32) {
        self.browse_pkg_filter = filter;
        self.apply_browse_pkg_filter();
    }

    pub fn set_browse_pkg_type_filter(&mut self, filter: i32) {
        self.browse_pkg_type_filter = filter;
        self.apply_browse_pkg_filter();
    }

    fn apply_browse_pkg_filter(&mut self) {
        let filtered: Vec<Package> = self
            .browse_all_packages
            .iter()
            .filter(|p| {
                let status_ok = match self.browse_pkg_filter {
                    1 => p.installed,
                    2 => !p.installed,
                    _ => true,
                };
                let type_ok = match self.browse_pkg_type_filter {
                    1 => p.repo == "script",
                    2 => p.repo != "script",
                    _ => true,
                };
                status_ok && type_ok
            })
            .cloned()
            .collect();
        self.browse_paged.reset(filtered);
        self.browse_packages.set_vec(Vec::new());
        self.stats.packages_materialized += push_page(
            &mut self.browse_paged,
            &self.browse_packages,
            &self.icons,
            FIRST_PAGE + 25,
        ) as u64;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_browse_has_more(self.browse_paged.has_more());
        }
    }

    /// Ask the search module for one side-menu section (the page being opened).
    fn request_taxonomy(&mut self, kind: TaxonomyKind) {
        if !self.backend.supports(match kind {
            TaxonomyKind::Category => Feature::Categories,
            TaxonomyKind::Group => Feature::TaxonomyGroups,
            TaxonomyKind::Repository => Feature::TaxonomyRepositories,
        }) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_browse_loading(false);
            }
            return;
        }
        if self.taxonomy_sections.contains_key(&kind) {
            self.rebuild_browse();
            return;
        }
        if !self.taxonomy_pending.insert(kind) {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_browse_loading(true);
        }
        self.bus
            .publish(&Message::TaxonomySectionRequested { kind });
    }

    /// Put the rows of the current section on screen (families collapsed).
    fn rebuild_browse(&mut self) {
        let kind = self.browse_section.kind();
        let Some(all) = self.taxonomy_sections.get(&kind).cloned() else {
            self.request_taxonomy(kind);
            return;
        };
        self.browse_all = all;

        let mut rows = Vec::with_capacity(self.browse_all.len());
        let (mut top, mut deep) = (0usize, 0usize);
        for entry in &self.browse_all {
            // Member groups stay hidden until their family row is expanded.
            if entry.depth == 1 && !self.expanded.contains(&entry.parent) {
                continue;
            }
            if entry.depth == 0 {
                top += 1;
            } else {
                deep += 1;
            }
            let expanded = entry.expandable && self.expanded.contains(&entry.id);
            rows.push(convert::taxonomy(
                entry,
                self.icons.get(&entry.icon),
                expanded,
            ));
        }
        self.browse_entries.set_vec(rows);
        // Icon-theme pictures are requested by the rows that are actually on
        // screen (`browse_icon_needed`), not for the whole list.

        if let Some(ui) = self.ui.upgrade() {
            let status = match self.browse_section {
                BrowseSection::Categories => {
                    let custom = self
                        .browse_all
                        .iter()
                        .filter(|e| e.id.starts_with("addon:"))
                        .count();
                    if custom == 0 {
                        format!(
                            "{top} categories · {deep} subcategories · {}",
                            self.ui_meta.taxonomy_source_labels.categories
                        )
                    } else {
                        format!(
                            "{top} categories · {deep} subcategories · {custom} add-on categories"
                        )
                    }
                }
                BrowseSection::Groups => {
                    format!(
                        "{top} entries · {} groups · {}",
                        top + deep,
                        self.ui_meta.taxonomy_source_labels.groups
                    )
                }
                BrowseSection::Repositories => {
                    format!(
                        "{top} repositories · {}",
                        self.ui_meta.taxonomy_source_labels.repositories
                    )
                }
            };
            ui.set_browse_section(match self.browse_section {
                BrowseSection::Categories => 0,
                BrowseSection::Groups => 1,
                BrowseSection::Repositories => 2,
            });
            ui.set_browse_title(self.browse_section.title().into());
            ui.set_browse_status(status.into());
            ui.set_browse_loading(false);
        }
        self.try_open_pending_browse();
    }

    /// A drawer row was chosen: show that section, starting at its list.
    pub fn open_browse(&mut self, section: i32) {
        // A manual visit always wins over an unfinished CLI deep link.
        self.pending_browse = None;
        self.show_browse(section);
    }

    /// Show one side-menu section without touching a pending CLI target.
    fn show_browse(&mut self, section: i32) {
        let next = BrowseSection::from_int(section);
        if self.browse_section != next {
            self.browse_open = None;
            // A different side-menu section: drop the cached sections so
            // only the one on screen is held (memory governor).
            self.taxonomy_sections.clear();
            self.taxonomy_pending.clear();
        }
        self.browse_section = next;
        self.return_view = None;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_browse_section(section);
        ui.set_browse_title(next.title().into());
        ui.set_browse_entry_open(false);
        ui.set_browse_entry_title("".into());
        ui.set_browse_entry_subtitle("".into());
        ui.set_browse_has_more(false);
        self.browse_packages.set_vec(Vec::new());
        ui.set_view(AppView::Browse);
        self.request_taxonomy(next.kind());
    }

    /// CLI: open a section, then the row matching `target` as soon as its
    /// taxonomy arrives. An empty target just opens the section list.
    pub fn open_browse_target(&mut self, section: i32, target: &str) {
        let target = target.trim();
        self.pending_browse = if target.is_empty() {
            None
        } else {
            Some((BrowseSection::from_int(section), target.to_string()))
        };
        self.show_browse(section);
        self.try_open_pending_browse();
    }

    /// Open the row a CLI deep link is waiting for, once its data is here.
    fn try_open_pending_browse(&mut self) {
        let Some((section, target)) = self.pending_browse.clone() else {
            return;
        };
        if self.browse_section != section || !self.taxonomy_sections.contains_key(&section.kind())
        {
            return;
        }
        let Some(found) = select_taxonomy_entry(&self.browse_all, &target).cloned() else {
            log::warn!(
                "[ui] no {} matches {:?}",
                section.title().to_ascii_lowercase(),
                target
            );
            self.pending_browse = None;
            return;
        };
        // Clear before rebuilding/opening so nothing can run this twice.
        self.pending_browse = None;
        let mut found = found;
        if found.expandable {
            // A family row only expands: open its base group (same id), or
            // the first member when the family has no base group.
            self.expanded.insert(found.id.clone());
            self.rebuild_browse();
            let child = self
                .browse_all
                .iter()
                .find(|e| e.parent == found.id && e.id == found.id)
                .or_else(|| self.browse_all.iter().find(|e| e.parent == found.id))
                .cloned();
            let Some(child) = child else {
                log::warn!("[ui] family {:?} has no member groups", found.id);
                return;
            };
            found = child;
        } else if !found.parent.is_empty() {
            // Member groups of a collapsed family are not drawn until their
            // family is expanded; expand it first.
            self.expanded.insert(found.parent.clone());
            self.rebuild_browse();
        }
        self.open_browse_entry(found);
    }

    /// A row of the browse page was clicked.
    pub fn browse_entry_clicked(&mut self, entry: crate::UiTaxonomyEntry) {
        self.pending_browse = None;
        let id = entry.id.to_string();
        // Families expand in place; their member groups then open normally.
        if entry.expandable {
            if !self.expanded.remove(&id) {
                self.expanded.insert(id);
            }
            self.rebuild_browse();
            return;
        }
        let Some(found) = self.browse_all.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        self.open_browse_entry(found);
    }

    /// Show the packages of one already-resolved taxonomy row.
    fn open_browse_entry(&mut self, found: TaxonomyEntry) {
        let kind = self.browse_section.kind();
        let id = found.id.clone();
        self.browse_open = Some((kind, id.clone()));
        self.browse_all_packages.clear();
        self.browse_pkg_filter = 0;
        self.browse_pkg_type_filter = 0;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_browse_pkg_filter(0);
        ui.set_browse_pkg_type_filter(0);
        ui.set_browse_entry_open(true);
        ui.set_browse_entry_title(found.title.as_str().into());
        ui.set_browse_entry_subtitle(found.subtitle.as_str().into());
        ui.set_browse_loading(true);
        ui.set_browse_has_more(false);
        self.browse_packages.set_vec(Vec::new());
        self.bus
            .publish(&Message::TaxonomyPackagesRequested { kind, id });
    }

    /// Back of the browse page: close the open entry, then the page itself.
    pub fn browse_back(&mut self) {
        self.pending_browse = None;
        if self.browse_open.take().is_some() {
            self.browse_all_packages.clear();
            self.browse_pkg_filter = 0;
            self.browse_pkg_type_filter = 0;
            let Some(ui) = self.ui.upgrade() else { return };
            ui.set_browse_pkg_filter(0);
            ui.set_browse_pkg_type_filter(0);
            ui.set_browse_entry_open(false);
            ui.set_browse_entry_title("".into());
            ui.set_browse_entry_subtitle("".into());
            ui.set_browse_loading(false);
            ui.set_browse_has_more(false);
            self.browse_packages.set_vec(Vec::new());
        } else {
            // Leaving the browse page for good: shrink its retained rows.
            trim_to(&mut self.browse_paged, &self.browse_packages, FIRST_PAGE + 25);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_view(AppView::Main);
            }
        }
    }

    pub fn browse_more(&mut self) {
        self.stats.packages_materialized += push_page(
            &mut self.browse_paged,
            &self.browse_packages,
            &self.icons,
            PAGE * 2,
        ) as u64;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_browse_has_more(self.browse_paged.has_more());
        }
    }

    /// "Home" in the drawer.
    pub fn menu_home(&mut self) {
        self.return_view = None;
        self.pending_browse = None;
        self.pending_addons = None;
        self.start_search("");
        self.request_home();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Main);
        }
    }

    // ───────────────────── CLI deep links (-open-page) ─────────────────────

    /// CLI: show Home (the search box empty).
    pub fn open_home_page(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Main);
            ui.set_active_tab(0);
            ui.set_search_query("".into());
            ui.set_menu_open(false);
            ui.set_settings_section("".into());
        }
        self.menu_home();
    }

    /// CLI: put `query` in the search box and show the results grid.
    pub fn open_search_page(&mut self, query: &str) {
        self.pending_browse = None;
        self.pending_addons = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Main);
            ui.set_active_tab(0);
            ui.set_search_query(query.into());
            ui.set_menu_open(false);
            ui.set_settings_section("".into());
        }
        self.start_search(query);
    }

    /// CLI: the Updates tab, with a fresh check.
    pub fn open_updates_page(&mut self) {
        self.pending_browse = None;
        self.pending_addons = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Main);
            ui.set_active_tab(1);
            ui.set_menu_open(false);
            ui.set_settings_section("".into());
        }
        self.tab_changed(1);
    }

    /// CLI: the Installed tab, with a fresh list.
    pub fn open_installed_page(&mut self) {
        self.pending_browse = None;
        self.pending_addons = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Main);
            ui.set_active_tab(2);
            ui.set_menu_open(false);
            ui.set_settings_section("".into());
        }
        self.tab_changed(2);
    }

    /// CLI: Settings, optionally filtered to one section. A secondary
    /// manager id/name opens that manager's page, and `second` opens the
    /// manager list.
    pub fn open_settings_page(&mut self, section: &str) {
        let section = section.trim();
        if matches!(
            section.to_ascii_lowercase().as_str(),
            "second" | "second-package-managers" | "second-managers" | "managers"
        ) {
            self.open_second_settings_page(None);
            return;
        }
        if !section.is_empty() {
            let manager = self
                .second_managers
                .iter()
                .find(|manager| {
                    manager.id.eq_ignore_ascii_case(section)
                        || manager.label.eq_ignore_ascii_case(section)
                })
                .map(|manager| manager.id.clone());
            if let Some(manager) = manager {
                self.open_second_settings_page(Some(&manager));
                return;
            }
        }
        let section = match section.to_ascii_lowercase().as_str() {
            "appearance" | "theme" | "look" => "appearance",
            "engine" | "backends" | "backend" => "engine",
            "storage" | "cache" => "storage",
            "about" | "version" => "about",
            "" => "",
            other => {
                log::warn!("[ui] unknown settings section {other:?}; showing every section");
                ""
            }
        };
        self.pending_browse = None;
        self.pending_addons = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_settings_section(section.into());
            ui.set_view(AppView::Settings);
            ui.set_menu_open(false);
        }
    }

    /// CLI: the second-package-manager list, or one manager's own page.
    pub fn open_second_settings_page(&mut self, manager: Option<&str>) {
        self.pending_browse = None;
        self.pending_addons = None;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_menu_open(false);
        ui.set_settings_section("".into());
        if let Some(manager) = manager.map(str::trim).filter(|m| !m.is_empty()) {
            let found = self.second_managers.iter().find(|entry| {
                entry.id.eq_ignore_ascii_case(manager)
                    || entry.label.eq_ignore_ascii_case(manager)
            });
            if let Some(entry) = found {
                let id = entry.id.clone();
                ui.set_second_manager_id(id.clone());
                ui.set_second_manager_title(entry.label.clone());
                ui.set_view(AppView::SecondPage);
                if id == "flatpak" {
                    self.open_flatpak_settings();
                }
                return;
            }
            log::warn!("[ui] no compiled secondary package manager matches {manager:?}");
        }
        ui.set_view(AppView::SecondSettings);
    }

    fn on_icon(&mut self, name: String, path: String) {
        let Ok(img) = Image::load_from_path(Path::new(&path)) else {
            self.record_failed_image(
                name.clone(),
                path,
                "Image::load_from_path failed".into(),
                "IconLoader".into(),
            );
            return;
        };
        let load_ms = self
            .icon_request_times
            .remove(&name)
            .map(|t| t.elapsed().as_millis() as u64);
        let sz = img.size();
        let decoded_bytes = u64::from(sz.width) * u64::from(sz.height) * 4;
        let format = Path::new(&path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_uppercase())
            .unwrap_or_else(|| "UNKNOWN".to_string());
        self.icon_meta.insert(
            name.clone(),
            ImageMeta {
                source: path,
                format,
                width: sz.width,
                height: sz.height,
                decoded_bytes,
                load_time_ms: load_ms,
                in_disk_cache: true,
            },
        );
        self.stats.icons_loaded += 1;
        self.each_model(|m| patch_rows(m, &name, |r| r.icon = img.clone()));
        for i in 0..self.featured.row_count() {
            if let Some(mut row) = self
                .featured
                .row_data(i)
                .filter(|r| r.pkg.name.as_str() == name)
            {
                row.pkg.icon = img.clone();
                self.featured.set_row_data(i, row);
            }
        }
        // Side-menu rows ask for their icon-theme picture by icon name.
        for i in 0..self.browse_entries.row_count() {
            if let Some(mut row) = self
                .browse_entries
                .row_data(i)
                .filter(|r| r.icon_key.as_str() == name)
            {
                row.icon = img.clone();
                self.browse_entries.set_row_data(i, row);
            }
        }
        if let Some(m) = self.script_options.as_ref() {
            for i in 0..m.row_count() {
                if let Some(mut row) = m.row_data(i).filter(|r| r.icon_key.as_str() == name) {
                    row.icon = img.clone();
                    m.set_row_data(i, row);
                }
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            let mut cur = ui.get_current_package();
            if cur.name.as_str() == name {
                cur.icon = img.clone();
                ui.set_current_package(cur);
            }
        }
        // Cap-preserving insert: at 300 pictures, the least recently used
        // icon that is not on screen yields its place (a cheap re-fetch when
        // it becomes visible again).
        let protect = self.visible_icon_names();
        self.icons.insert(name, img, &protect);
    }

    fn on_finished(&mut self, op: Operation, success: bool) {
        self.flush_console();
        let was_update = self
            .ui
            .upgrade()
            .is_some_and(|ui| ui.get_current_install().kind == OpKind::Update);
        self.patch_install(|s| {
            s.phase = OpPhase::Done;
            s.success = success;
            if success {
                s.progress = 1.0;
            }
        });
        if !success {
            return;
        }
        match &op {
            Operation::Install { name } => {
                self.set_installed(name, true);
                if was_update {
                    // The backend owns update detection: hide the action now
                    // and let its exact answer refresh the version and flags.
                    self.set_update_available(name, false);
                    self.page_exact_requests.insert(name.clone());
                    self.bus
                        .publish(&Message::ExactRequested { name: name.clone() });
                    // Sizes and the dependency plan changed with the version.
                    self.bus
                        .publish(&Message::DetailsRequested { name: name.clone() });
                    self.request_updates();
                }
            }
            Operation::Remove { name, .. } => self.set_installed(name, false),
            Operation::SystemUpgrade
            | Operation::SystemDowngrade
            | Operation::Downgrade { .. } => self.request_updates(),
            Operation::InstallFile { .. } => {
                if let Some(pkg) = self.current.clone() {
                    self.set_installed(&pkg.name, true);
                }
            }
        }
        if self.ui.upgrade().is_some_and(|ui| ui.get_active_tab() == 2) {
            self.refresh_installed();
        }
        // Installed counts in the side menu changed. Only the section on screen
        // (if any) is discovered again.
        self.taxonomy_sections.clear();
        self.taxonomy_pending.clear();
        if self
            .ui
            .upgrade()
            .is_some_and(|ui| ui.get_view() == AppView::Browse)
        {
            self.request_taxonomy(self.browse_section.kind());
        }
    }

    // ───────────────────────── scripts ─────────────────────────

    fn on_script_view(&mut self, view: ScriptViewData) {
        self.script_seq = view.seq;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_script_selected(view.preselected.map_or(-1, |i| i as i32));
        ui.set_script_checked_count(view.options.iter().filter(|o| o.checked).count() as i32);
        match &view.input {
            Some(input) => {
                self.script_input_rules = Some(input.rules.clone());
                self.script_input_has_validate = input.has_validate;
                self.script_input_verified = input.verified;
                self.script_input_title = view.title.clone();
                // Re-published verdicts carry the text the user already has:
                // leave it (and the cursor) alone when it is unchanged.
                if ui.get_script_input_text().as_str() != input.value {
                    ui.set_script_input_text(input.value.as_str().into());
                }
                let blank = input.rules.is_blank(&input.value);
                ui.set_script_input_error(if blank { "".into() } else { input.error.as_str().into() });
                ui.set_script_input_valid(input_valid_now(&input.rules, input.has_validate, input.verified, &input.value));
                // A validate command exists and has not judged this text yet
                // (and this publish is not already its refusal): ask the
                // engine to judge the current value now.
                if input.has_validate && !input.verified && input.error.is_empty() {
                    self.bus.publish(&Message::ScriptInputEdited {
                        seq: view.seq,
                        text: input.value.clone(),
                    });
                }
            }
            None => {
                self.script_input_rules = None;
                self.script_input_has_validate = false;
                self.script_input_verified = false;
                ui.set_script_input_valid(true);
                ui.set_script_input_error("".into());
            }
        }
        let (ui_view, options) = convert::script_view(&view, |k| self.icons.get(k).cloned());
        self.script_options = Some(options);
        ui.set_script_view(ui_view);
        let missing: Vec<String> = view
            .options
            .iter()
            .filter(|o| !o.icon.is_empty())
            .map(|o| o.icon.clone())
            .collect();
        // A script screen is modal: its option pictures are always on screen.
        self.script_visible_icon_keys = view
            .options
            .iter()
            .filter(|o| !o.icon.is_empty())
            .map(|o| o.icon.clone())
            .collect();
        if !view.busy {
            // a screen that needs the user always comes back to the front
            ui.set_script_minimized(false);
        }
        ui.set_script_active(true);
        self.request_icons(missing);
    }

    /// A check box was clicked.
    pub fn script_option_toggled(&mut self, i: usize) {
        let Some(m) = self.script_options.as_ref() else {
            return;
        };
        if let Some(mut row) = m.row_data(i) {
            row.checked = !row.checked;
            m.set_row_data(i, row);
        }
        let n = (0..m.row_count())
            .filter(|&j| m.row_data(j).is_some_and(|r| r.checked))
            .count();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_script_checked_count(n as i32);
        }
    }

    /// The text box changed (keystroke, paste, or a dialog pick): validate
    /// the *current* text. Any earlier verdict — a pick that was valid a
    /// moment ago, a script check that passed — is void from this instant:
    /// Continue stays disabled until the declarative rules pass *and* (when
    /// the field has a `validate` command) the engine has accepted this new
    /// text. An untouched empty box stays silent (no error text), it just
    /// stays disabled.
    pub fn script_input_edited(&mut self, text: &str) {
        let Some(rules) = self.script_input_rules.clone() else {
            return;
        };
        let Some(ui) = self.ui.upgrade() else { return };
        self.script_input_verified = false;
        ui.set_script_input_valid(input_valid_now(&rules, self.script_input_has_validate, false, text));
        match rules.validate(text) {
            Ok(()) => ui.set_script_input_error("".into()),
            Err(e) => {
                let blank = rules.is_blank(text);
                ui.set_script_input_error(if blank { "".into() } else { e.into() });
            }
        }
        // Declaratively acceptable (or a skippable blank): let the engine run
        // the field's validate command on this text and answer with a fresh
        // verdict. Declaratively refused text never reaches the script.
        if self.script_input_has_validate && rules.accepts(text) {
            self.bus.publish(&Message::ScriptInputEdited {
                seq: self.script_seq,
                text: text.to_string(),
            });
        }
    }

    /// The folder icon beside a `path_picker` box: open the desktop's dialog
    /// on its own thread (it waits for the user) and put the answer back
    /// into the box on the UI thread.
    pub fn script_pick_path(&mut self) {
        let Some(rules) = self.script_input_rules.clone() else {
            return;
        };
        if self.script_picking {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        self.script_picking = true;
        let current = ui.get_script_input_text().to_string();
        let title = self.script_input_title.clone();
        std::thread::spawn(move || {
            let picked = crate::picker::pick_blocking(&rules, &title, &current);
            let _ = slint::invoke_from_event_loop(move || {
                with_state(|st| st.script_picked(picked));
            });
        });
    }

    fn script_picked(&mut self, picked: crate::picker::Pick) {
        self.script_picking = false;
        use crate::picker::Pick;
        match picked {
            Pick::Path(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_script_input_text(p.as_str().into());
                }
                self.script_input_edited(&p);
            }
            Pick::Cancelled => {}
            Pick::Unavailable(msg) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_script_input_error(msg.into());
                }
            }
        }
    }

    fn on_script_ended(&mut self, success: bool) {
        self.script_running = false;
        self.script_input_rules = None;
        self.script_input_has_validate = false;
        self.script_input_verified = false;
        self.script_picking = false;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_script_active(false);
        ui.set_script_minimized(false);
        ui.set_script_running_id("".into());
        ui.set_script_input_valid(true);
        ui.set_script_input_error("".into());
        // The install record may have changed: refresh the open add-on page.
        if let Some(cur) = self.current.clone().filter(|c| c.repo == "script") {
            self.bus
                .publish(&Message::ScriptInfoRequested { id: cur.name });
        }
        if success {
            // A script may have installed or removed packages.
            match ui.get_active_tab() {
                1 => self.request_updates(),
                2 => self.refresh_installed(),
                _ => {}
            }
        }
        // The script may have written or removed an install record that a
        // settings-navigation condition reads.
        self.refresh_second_nav();
    }

    /// A card was clicked: packages and scripts both open their own page.
    pub fn app_clicked(&mut self, pkg: Package) {
        if self.open_flatpak_if_flatpak(&pkg) {
            return;
        }
        if self.open_prefixed_if_any(&pkg.name) {
            return;
        }
        self.open_package(pkg, false);
    }

    pub fn preview_package(&mut self, pkg: Package) {
        if self.open_flatpak_if_flatpak(&pkg) {
            return;
        }
        if self.open_prefixed_if_any(&pkg.name) {
            return;
        }
        self.load_package(pkg, false, false);
    }

    /// `categories.json` may contain `flatpak/<id>` or `script/<id>` entries.
    /// They open the matching Flatpak or add-on package page.
    pub fn open_prefixed_if_any(&mut self, raw: &str) -> bool {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("flatpak/") {
            let (kind, id) = match rest.strip_prefix("runtime/") {
                Some(n) => (tux_abi::second_package_manager::SecondPackageKind::Runtime, n),
                None => (tux_abi::second_package_manager::SecondPackageKind::App, rest),
            };
            if id.is_empty() {
                return false;
            }
            self.request_flatpak_details(tux_abi::second_package_manager::SecondPackageTarget {
                manager: "flatpak".into(),
                native_id: id.to_string(),
                kind,
                ..Default::default()
            });
            return true;
        }
        if let Some(id) = trimmed.strip_prefix("script/") {
            if id.is_empty() {
                return false;
            }
            self.open_by_name(id.to_string());
            return true;
        }
        false
    }

    /// "Run script" on a script's page. When the page knows that a newer
    /// version is available, the same button is the "Update" action.
    pub fn run_current_script(&mut self) {
        if let Some(cur) = self.current.clone().filter(|c| c.repo == "script") {
            match self.script_update_version() {
                Some(version) => self.run_script(cur.name, false, Some(version)),
                None => self.start_script(cur.name),
            }
        }
    }

    fn on_script_info(&mut self, id: String, info: Option<ScriptInfo>) {
        if self.current.as_ref().map(|c| c.name.as_str()) != Some(id.as_str()) {
            return; // the user already moved on
        }
        let Some(info) = info else {
            self.script_page = None;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_current_script_info(UiScriptInfo {
                    loaded: true,
                    author: "—".into(),
                    source: "File not found".into(),
                    ..Default::default()
                });
            }
            return;
        };
        let dynamic = info.version_dynamic
            || info.download_dynamic
            || info.extracted_dynamic
            || info.installed_dynamic;
        // Keep values already computed for this add-on (e.g. when the page is refreshed after a run).
        let keep = self
            .script_page
            .take()
            .filter(|p| p.id == id && p.state == ValuesState::Done);
        let (values, state) = match keep {
            Some(p) => (p.values, ValuesState::Done),
            None if !dynamic => (ScriptValues::default(), ValuesState::Static),
            None if info.needs_confirm => (ScriptValues::default(), ValuesState::NeedsConfirm),
            None => {
                // Shipped with the store: safe to compute right away.
                self.bus.publish(&Message::ScriptEvalRequested {
                    id: id.clone(),
                    confirmed: false,
                });
                (ScriptValues::default(), ValuesState::Calculating)
            }
        };
        self.script_page = Some(ScriptPage {
            id,
            info,
            values,
            state,
        });
        self.show_script_page();
    }

    fn on_script_values(&mut self, id: String, values: ScriptValues) {
        let Some(page) = self.script_page.as_mut().filter(|p| p.id == id) else {
            return;
        };
        page.values = values;
        page.state = ValuesState::Done;
        self.show_script_page();
    }

    /// "Calculate size and version" on a script from the user's own folder.
    pub fn eval_current_script(&mut self) {
        let Some(page) = self.script_page.as_mut() else {
            return;
        };
        page.state = ValuesState::Calculating;
        let id = page.id.clone();
        self.bus.publish(&Message::ScriptEvalRequested {
            id,
            confirmed: true,
        });
        self.show_script_page();
    }

    /// Put the page's facts on screen: sizes, version, installed state.
    fn show_script_page(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(page) = self.script_page.as_ref() else {
            return;
        };
        let (i, v, st) = (&page.info, &page.values, page.state);

        let mb = |m: u64| -> String {
            if m >= 1024 {
                format!("{:.1} GB", m as f64 / 1024.0)
            } else {
                format!("{m} MB")
            }
        };
        // written value, or the computed one with a status text while it is missing
        let field =
            |written: Option<u64>, dynamic: bool, computed: Option<u64>| -> (String, Option<u64>) {
                if !dynamic {
                    return (written.map_or("Not specified".into(), mb), written);
                }
                match (st, computed) {
                    (ValuesState::Done, Some(m)) => (mb(m), Some(m)),
                    (ValuesState::Done, None) => ("Unavailable".into(), None),
                    (ValuesState::NeedsConfirm, _) => ("Not calculated".into(), None),
                    _ => ("Calculating…".into(), None),
                }
            };
        let (download, dl) = field(i.download_mb, i.download_dynamic, v.download_mb);
        let (extracted, ex) = field(i.extracted_mb, i.extracted_dynamic, v.extracted_mb);
        let (installed, ins) = field(i.installed_mb, i.installed_dynamic, v.installed_mb);

        let free_mb = i.free_bytes / (1024 * 1024);
        let needed = ex.or(ins).unwrap_or(0) + dl.unwrap_or(0);
        let version = if i.version_dynamic {
            match (st, v.version.clone()) {
                (ValuesState::Done, Some(x)) => x,
                (ValuesState::Done, None) => "unknown".into(),
                (ValuesState::NeedsConfirm, _) => "not calculated".into(),
                _ => "calculating…".into(),
            }
        } else {
            i.version.clone()
        };

        let installed_text = if i.installed {
            let date = ymd(i.installed_at);
            if i.installed_version.is_empty() {
                date
            } else {
                format!("{} · {date}", i.installed_version)
            }
        } else {
            String::new()
        };

        // The Run button becomes Update only when the newest known version is
        // strictly newer than the one in the install record. A dynamic version
        // that has not been computed yet cannot be judged (no Update).
        let update_available = update_version(i, v, st).is_some();

        ui.set_current_script_info(UiScriptInfo {
            loaded: true,
            author: if i.author.is_empty() {
                "Unknown".into()
            } else {
                i.author.as_str().into()
            },
            source: if i.user_script {
                "Your own add-on package".into()
            } else {
                "Included with Tux Store".into()
            },
            admin: if i.root_commands == 0 {
                "Not required".into()
            } else {
                format!(
                    "Required ({} command{})",
                    i.root_commands,
                    if i.root_commands == 1 { "" } else { "s" }
                )
                .into()
            },
            path: if i.user_script {
                i.path.as_str().into()
            } else {
                "".into()
            },
            download: download.into(),
            extracted: extracted.into(),
            installed_size: installed.into(),
            free: if i.free_bytes == 0 {
                "Unknown".into()
            } else {
                mb(free_mb).into()
            },
            low_space: i.free_bytes != 0 && needed > 0 && free_mb < needed,
            space_ratio: if free_mb == 0 {
                0.0
            } else {
                (needed as f32 / free_mb as f32).min(1.0)
            },
            note: i.note.as_str().into(),
            installed: i.installed,
            installed_text: installed_text.into(),
            can_uninstall: i.can_uninstall,
            needs_confirm: st == ValuesState::NeedsConfirm,
            update_available,
        });

        // The header: version text and the green "Installed" pill.
        let mut cur = ui.get_current_package();
        cur.version = version.as_str().into();
        cur.installed = i.installed;
        ui.set_current_package(cur);
    }

    /// "Uninstall" on an installed add-on package's page.
    pub fn uninstall_current_script(&mut self) {
        if let Some(cur) = self.current.clone().filter(|c| c.repo == "script") {
            self.run_script(cur.name, true, None);
        }
    }

    /// The newer version of the open add-on, when the page knows one.
    fn script_update_version(&self) -> Option<String> {
        let page = self.script_page.as_ref()?;
        update_version(&page.info, &page.values, page.state)
    }

    fn start_script(&mut self, id: String) {
        self.run_script(id, false, None);
    }

    fn run_script(&mut self, id: String, uninstall: bool, update_version: Option<String>) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.script_running || ui.get_current_install().phase == OpPhase::Running {
            return;
        }
        self.stats.operations_started += 1;
        self.script_running = true;
        ui.set_script_minimized(false);
        ui.set_script_running_id(id.as_str().into());
        self.console.clear();
        self.console_dirty = true;
        ui.set_script_has_output(false);
        ui.set_script_progress(0.0);
        ui.set_script_progress_label("".into());
        if uninstall {
            self.bus.publish(&Message::ScriptUninstallRequested { id });
        } else if let Some(version) = update_version {
            self.bus.publish(&Message::ScriptUpdateRequested { id, version });
        } else {
            self.bus.publish(&Message::ScriptStartRequested { id });
        }
    }

    /// A button of the script dialog (the option selection lives in Slint).
    pub fn script_button(&mut self, button: usize) {
        let Some(ui) = self.ui.upgrade() else { return };
        // Hard gate, whatever the button's enabled state claims: on a
        // text-input screen, Continue (button 0) is only ever published with
        // a *currently* valid text — declarative rules passed and, when the
        // field has a validate command, the engine has accepted this exact
        // text. An edit after a pick therefore cannot sneak through.
        if button == 0 {
            if let Some(rules) = self.script_input_rules.clone() {
                let text = ui.get_script_input_text().to_string();
                if !input_valid_now(&rules, self.script_input_has_validate, self.script_input_verified, &text) {
                    self.script_input_edited(&text);
                    return;
                }
            }
        }
        let sel = ui.get_script_selected();
        let selected = usize::try_from(sel).ok();
        let checked: Vec<usize> = self
            .script_options
            .as_ref()
            .map(|m| {
                (0..m.row_count())
                    .filter(|&j| m.row_data(j).is_some_and(|r| r.checked))
                    .collect()
            })
            .unwrap_or_default();
        self.bus.publish(&Message::ScriptAction {
            seq: self.script_seq,
            button,
            selected,
            checked,
            text: ui.get_script_input_text().to_string(),
        });
    }

    // ───────────────────────── helpers ─────────────────────────

    fn each_model(&self, mut f: impl FnMut(&VecModel<UiPackage>)) {
        for m in self.section_models.iter().chain([
            &self.search,
            &self.installed,
            &self.updates,
            &self.addons,
            &self.suggestions,
            &self.browse_packages,
        ]) {
            f(m);
        }
    }

    /// Which card grid, if any, is on screen right now (nothing else shows
    /// package cards: the shelves and the side-menu rows report their own
    /// icons). The grids' `icons-needed` callbacks fire only for the one that
    /// can actually display cards.
    fn active_grid(&self) -> Option<&'static str> {
        let ui = self.ui.upgrade()?;
        match (ui.get_view(), ui.get_active_tab()) {
            (AppView::Main, 0) => {
                if ui.get_search_query().as_str().is_empty() {
                    Some("home")
                } else {
                    Some("search")
                }
            }
            (AppView::Main, 2) => Some("installed"),
            (AppView::Main, 1) => Some("updates"),
            (AppView::Browse, _) => Some("browse"),
            (AppView::Addons, _) => Some("addons"),
            _ => None,
        }
    }

    /// Remember the row range a grid reported as on screen, so the memory
    /// governor knows which icons may not be evicted. The grids re-report when
    /// they scroll, when their model changes, and on every icon refresh, so the
    /// stored range is always the one currently in the viewport (a stale range
    /// can only over-protect, never under-protect).
    fn set_visible_range(&mut self, view: &'static str, first: i32, last: i32) {
        self.visible_ranges.insert(view, (first.max(0), last.max(0)));
    }

    /// Every icon name on screen right now. The memory governor never evicts
    /// one of these; anything else is fair game under pressure.
    fn visible_icon_names(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        match self.active_grid() {
            Some("home") => {
                for (i, m) in self.section_models.iter().enumerate() {
                    if let Some((first, last)) = self.home_shelf_ranges.get(&i) {
                        for name in names_in_range(m, *first, *last) {
                            set.insert(name);
                        }
                    }
                }
            }
            Some(view) => {
                let model = match view {
                    "search" => &self.search,
                    "installed" => &self.installed,
                    "updates" => &self.updates,
                    "browse" => &self.browse_packages,
                    _ => &self.addons,
                };
                if let Some((first, last)) = self.visible_ranges.get(view) {
                    for name in names_in_range(model, *first, *last) {
                        set.insert(name);
                    }
                }
            }
            None => {}
        }
        // The open package page shows its own icon (and, while one is open,
        // the "apps you might like" strip shows up to 8 cards).
        if let Some(c) = self.current.as_ref() {
            set.insert(c.name.clone());
            for name in names_in_range(&self.suggestions, 0, self.suggestions.row_count() as i32 - 1) {
                set.insert(name);
            }
        }
        // Icon-theme pictures are cached under the icon name, not a package
        // name; what has been requested for the rows on screen is exactly
        // what is visible there.
        set.extend(self.browse_visible_icon_keys.iter().cloned());
        if self.script_page.is_some() {
            set.extend(self.script_visible_icon_keys.iter().cloned());
        }
        set
    }

    /// Forget every loaded icon and ask the thumbnail module again for the ones
    /// on screen (after the cache was cleared / the icon theme changed).
    fn reload_icons(&mut self) {
        self.icons.clear();
        self.icon_requested.clear();

        self.each_model(|m| {
            for i in 0..m.row_count() {
                if let Some(mut row) = m.row_data(i) {
                    row.icon = Image::default();
                    m.set_row_data(i, row);
                }
            }
        });
        for i in 0..self.featured.row_count() {
            if let Some(mut row) = self.featured.row_data(i) {
                row.pkg.icon = Image::default();
                self.featured.set_row_data(i, row);
            }
        }
        // Icon-theme pictures of the side-menu rows are cached under their icon
        // name, not a package name.
        for i in 0..self.browse_entries.row_count() {
            if let Some(mut row) = self.browse_entries.row_data(i) {
                row.icon = Image::default();
                self.browse_entries.set_row_data(i, row);
            }
        }
        let mut current = String::new();
        if let Some(ui) = self.ui.upgrade() {
            let mut cur = ui.get_current_package();
            if !cur.name.is_empty() {
                current = cur.name.to_string();
                cur.icon = Image::default();
                ui.set_current_package(cur);
            }
            // Cards on screen ask again; off-screen cards stay without a
            // picture until they are actually shown.
            ui.set_icon_refresh_tick(ui.get_icon_refresh_tick().wrapping_add(1));
        }
        if !current.is_empty() {
            self.request_icons(vec![current]);
        }
    }

    fn request_icons(&mut self, names: Vec<String>) {
        let now = std::time::Instant::now();
        for name in names {
            if self.icon_requested.insert(name.clone()) {
                self.stats.icons_requested += 1;
                self.icon_request_times.insert(name.clone(), now);
                self.bus.publish(&Message::IconRequested { name, size: 64 });
            }
        }
    }

    /// Visible rows of the search grid.
    pub fn search_icons_needed(&mut self, first: i32, last: i32) {
        self.set_visible_range("search", first, last);
        let names = names_in_range(&self.search, first, last);
        self.icons.touch_many(&names);
        self.request_icons(names);
    }

    /// Visible rows of the Installed grid.
    pub fn installed_icons_needed(&mut self, first: i32, last: i32) {
        self.set_visible_range("installed", first, last);
        let names = names_in_range(&self.installed, first, last);
        self.icons.touch_many(&names);
        self.request_icons(names);
    }

    /// Visible cards of the Updates grid.
    pub fn updates_icons_needed(&mut self, first: i32, last: i32) {
        self.set_visible_range("updates", first, last);
        let names = names_in_range(&self.updates, first, last);
        self.icons.touch_many(&names);
        self.request_icons(names);
    }

    /// Visible cards of the packages of one side-menu entry.
    pub fn browse_icons_needed(&mut self, first: i32, last: i32) {
        self.set_visible_range("browse", first, last);
        let names = names_in_range(&self.browse_packages, first, last);
        self.icons.touch_many(&names);
        self.request_icons(names);
    }

    /// Visible cards of the add-ons list.
    pub fn addons_icons_needed(&mut self, first: i32, last: i32) {
        self.set_visible_range("addons", first, last);
        let names = names_in_range(&self.addons, first, last);
        self.icons.touch_many(&names);
        self.request_icons(names);
    }

    /// One visible side-menu row asked for its icon-theme picture.
    pub fn browse_icon_needed(&mut self, key: String) {
        if !key.is_empty() {
            self.browse_visible_icon_keys.insert(key.clone());
            self.icons.touch(&key);
            self.request_icons(vec![key]);
        }
    }

    fn patch_install(&self, f: impl FnOnce(&mut UiInstallState)) {
        if let Some(ui) = self.ui.upgrade() {
            let mut s = ui.get_current_install();
            f(&mut s);
            ui.set_current_install(s);
        }
    }

    fn set_installed(&mut self, name: &str, installed: bool) {
        self.each_model(|m| patch_rows(m, name, |r| r.installed = installed));
        for i in 0..self.featured.row_count() {
            if let Some(mut row) = self
                .featured
                .row_data(i)
                .filter(|r| r.pkg.name.as_str() == name)
            {
                row.pkg.installed = installed;
                self.featured.set_row_data(i, row);
            }
        }
        self.search_paged.patch_installed(name, installed);
        if let Some(cur) = self.current.as_mut().filter(|c| c.name == name) {
            cur.installed = installed;
        }
        if let Some(ui) = self.ui.upgrade() {
            let mut cur = ui.get_current_package();
            if cur.name.as_str() == name {
                cur.installed = installed;
                ui.set_current_package(cur);
            }
        }
    }

    /// A package update finished: hide the action immediately. The backend's
    /// exact answer follows and refreshes the version and every flag.
    fn set_update_available(&mut self, name: &str, update_available: bool) {
        self.each_model(|m| {
            patch_rows(m, name, |r| r.update_available = update_available)
        });
        for i in 0..self.featured.row_count() {
            if let Some(mut row) = self
                .featured
                .row_data(i)
                .filter(|r| r.pkg.name.as_str() == name)
            {
                row.pkg.update_available = update_available;
                self.featured.set_row_data(i, row);
            }
        }
        self.search_paged.patch_update(name, update_available);
        self.installed_paged.patch_update(name, update_available);
        self.browse_paged.patch_update(name, update_available);
        for p in self
            .installed_all
            .iter_mut()
            .chain(self.browse_all_packages.iter_mut())
            .chain(self.featured_packages.iter_mut())
            .filter(|p| p.name == name)
        {
            p.update_available = update_available;
        }
        if let Some(cur) = self.current.as_mut().filter(|c| c.name == name) {
            cur.update_available = update_available;
        }
        if let Some(ui) = self.ui.upgrade() {
            let mut cur = ui.get_current_package();
            if cur.name.as_str() == name {
                cur.update_available = update_available;
                ui.set_current_package(cur);
            }
        }
    }

    /// Apply the backend's authoritative package row to the page and every
    /// cached list. The UI copies fields; it never derives `update_available`.
    fn apply_backend_package(&mut self, pkg: &Package) {
        self.each_model(|m| {
            patch_rows(m, &pkg.name, |r| {
                r.installed = pkg.installed;
                r.version = pkg.version.as_str().into();
                r.installed_version = pkg.installed_version.as_str().into();
                r.update_available = pkg.update_available;
            })
        });
        for i in 0..self.featured.row_count() {
            if let Some(mut row) = self
                .featured
                .row_data(i)
                .filter(|r| r.pkg.name.as_str() == pkg.name)
            {
                row.pkg = convert::to_ui(pkg, self.icons.get(&pkg.name));
                self.featured.set_row_data(i, row);
            }
        }
        self.search_paged.patch_package(pkg);
        self.installed_paged.patch_package(pkg);
        self.browse_paged.patch_package(pkg);
        for p in self
            .installed_all
            .iter_mut()
            .chain(self.browse_all_packages.iter_mut())
            .chain(self.featured_packages.iter_mut())
            .filter(|p| p.name == pkg.name)
        {
            *p = pkg.clone();
        }
        if self
            .current
            .as_ref()
            .is_some_and(|c| c.name == pkg.name)
        {
            self.current = Some(pkg.clone());
            if let Some(ui) = self.ui.upgrade() {
                ui.set_current_package(convert::to_ui(pkg, self.icons.get(&pkg.name)));
            }
        }
    }

    /// Copy the console buffer into Slint if it changed (called by a timer).
    pub fn flush_console(&mut self) {
        if self.console_dirty {
            self.console_dirty = false;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_console_text(self.console.text().into());
            }
        }
    }

    /// Memory governor tick (called by a timer): read the process RSS, log it
    /// when `TUX_MEM_STATS=1`, and publish a `MemoryTick` so the modules can
    /// shed caches under pressure. The budget is *growth above the baseline*
    /// RSS sampled at the first tick (default 50 MB), not an absolute RSS —
    /// a store that idles at 90 MB must not evict forever. Under budget, no
    /// module reacts and behaviour is byte-for-byte identical to before the
    /// governor existed.
    pub fn mem_tick(&mut self) {
        let Some(rss_kb) = read_rss_kb() else {
            return; // not Linux, or /proc is unreadable: governor idles
        };
        if self.mem_baseline_kb == 0 {
            self.mem_baseline_kb = rss_kb;
        }
        let budget_mb = mem_budget_mb();
        let budget_kb = self.mem_baseline_kb + budget_mb * 1024;
        if std::env::var_os("TUX_MEM_STATS").is_some() {
            log::info!(
                "[mem] rss={} budget={} ratio={:.2}",
                rss_kb,
                budget_kb,
                rss_kb as f64 / budget_kb.max(1) as f64
            );
        }
        self.bus.publish(&Message::MemoryTick {
            rss_kb,
            budget_kb,
        });
        // The UI is the heaviest module (every icon it decodes is a second
        // copy of the pixels), so it sheds its own cache under pressure.
        self.mem_pressure(rss_kb, budget_kb);
    }

    /// Shed cached icons under memory pressure: at 50% over budget drop a
    /// quarter of the cache, above 150% drop half. Only icons that are not on
    /// screen ever go; each one is re-requested immediately, which is a cheap
    /// decode from the thumbnail module's disk cache if it becomes visible
    /// again.
    fn mem_pressure(&mut self, rss_kb: u64, budget_kb: u64) {
        let ratio = rss_kb as f64 / budget_kb.max(1) as f64;
        let keep = match ratio {
            _ if ratio >= 1.5 => 0.5, // evict 50%
            _ if ratio >= 1.0 => 0.8, // evict 25%
            _ => return,              // under budget: nothing to free
        };
        let target = (self.icons.len() as f64 * keep).floor() as usize;
        // Rows of lists nobody is looking at are cheap to release first.
        self.trim_inactive_models();
        let protect = self.visible_icon_names();
        let mut evicted = Vec::new();
        while self.icons.len() > target {
            // Everything left is on screen: stop.
            let Some(victim) = self.icons.oldest_unprotected(&protect) else {
                break;
            };
            self.discard_icon(&victim);
            evicted.push(victim);
        }
        if evicted.is_empty() {
            return;
        }
        self.recent_low_mem_warnings += 1;
        self.recent_mem_evictions += evicted.len() as u64;
        log::info!(
            "[mem] evicted {} icon{} over budget (ratio {:.2}, cache now {})",
            evicted.len(),
            if evicted.len() == 1 { "" } else { "s" },
            ratio,
            self.icons.len()
        );
        // Rows already on screen do not re-report their range, so ask for
        // each evicted icon directly; the grids bump their refresh tick so
        // any newly visible card reports again on the next frame.
        self.request_icons(evicted);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_icon_refresh_tick(ui.get_icon_refresh_tick().wrapping_add(1));
        }
    }

    /// Drop one icon from the LRU and blank every row that holds a copy of
    /// the pixels (a row holds its own copy; the LRU entry alone is only a
    /// second, ref-counted reference).
    fn discard_icon(&mut self, name: &str) {
        self.icons.remove(name);
        self.icon_requested.remove(name); // allowed to be requested again
        self.each_model(|m| patch_rows(m, name, |r| r.icon = Image::default()));
        for i in 0..self.featured.row_count() {
            if let Some(mut row) = self
                .featured
                .row_data(i)
                .filter(|r| r.pkg.name.as_str() == name)
            {
                row.pkg.icon = Image::default();
                self.featured.set_row_data(i, row);
            }
        }
        for i in 0..self.browse_entries.row_count() {
            if let Some(mut row) = self
                .browse_entries
                .row_data(i)
                .filter(|r| r.icon_key.as_str() == name)
            {
                row.icon = Image::default();
                self.browse_entries.set_row_data(i, row);
            }
        }
        if let Some(m) = self.script_options.as_ref() {
            for i in 0..m.row_count() {
                if let Some(mut row) = m.row_data(i).filter(|r| r.icon_key.as_str() == name) {
                    row.icon = Image::default();
                    m.set_row_data(i, row);
                }
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            let mut cur = ui.get_current_package();
            if cur.name.as_str() == name {
                cur.icon = Image::default();
                ui.set_current_package(cur);
            }
        }
    }

    // ───────────────────────── UI → bus ─────────────────────────

    pub fn startup(&mut self) {
        // Before anything asks a question, tell every module which backend to use.
        self.bus
            .publish(&Message::engine_changed(&self.active_engine_id));
        self.bus.publish(&Message::UiReady);
        self.flatpak_startup();
        if !self.backend.is_supported() {
            // The window shows the unsupported state; asking for data would
            // only start spinners nobody can complete.
            return;
        }
        // Home (visible at start-up) and the cover already on screen. Nothing
        // else: the side menu, search, tabs and package pages ask for their
        // data when they are opened.
        self.bus.publish(&Message::HomeRequested);
        if self.backend.supports(Feature::Search) {
            self.bus.publish(&Message::CoversRequested);
        }
    }

    /// The settings-navigation cards as Slint rows.
    fn nav_model(&self) -> ModelRc<UiSettingsNav> {
        let rows: Vec<UiSettingsNav> = self
            .second_nav
            .iter()
            .map(|entry| UiSettingsNav {
                id: entry.id.into(),
                manager: entry.manager.into(),
                title: entry.title.as_str().into(),
                subtitle: entry.subtitle.as_str().into(),
                completed: entry.completed,
                enabled: entry.enabled,
            })
            .collect();
        ModelRc::from(Rc::new(VecModel::from(rows)))
    }

    /// Re-evaluate the navigation cards: an add-on's install record may have
    /// changed since the page was built (a `Completed` rule depends on it).
    fn refresh_second_nav(&mut self) {
        let manager_ids: Vec<String> = self
            .second_managers
            .iter()
            .map(|manager| manager.id.to_string())
            .collect();
        self.second_nav =
            crate::settings_nav::resolve_entries(self.backend.kind, &manager_ids);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_second_nav_entries(self.nav_model());
        }
    }

    /// A navigation card on a secondary manager's settings page was clicked.
    /// The card's conditions were evaluated when the page was built: hidden
    /// cards never reach here, and a completed card is inert on purpose.
    pub fn second_nav_clicked(&mut self, id: &str) {
        let target = self
            .second_nav
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| {
                (entry.enabled && !entry.completed)
                    .then(|| entry.target.clone())
                    .flatten()
            });
        let Some(target) = target else { return };
        let Some(script) = tux_abi::script::load_all_for_cached(self.backend.kind)
            .into_iter()
            .find(|loaded| loaded.script.id == target)
        else {
            return;
        };
        self.open_package(script.script.package(), false);
    }

    /// The Engine setting changed: persist it, tell the backends, and refresh
    /// everything that was answered by the old engine.
    pub fn set_engine(&mut self, key: &str) {
        // Only engines the backend itself offers can be chosen.
        if !self.engine_options.iter().any(|opt| opt.id == key) {
            return;
        }
        if key == self.active_engine_id {
            return;
        }
        self.active_engine_id = key.to_string();
        let mut cfg = crate::config::load();
        cfg.engine = Some(key.to_string());
        crate::config::save(&cfg);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_engine(key.into());
        }

        self.bus.publish(&Message::engine_changed(key));
        self.request_home();
        self.refresh_installed();
        self.request_updates();
        // Different backend = different repositories / groups / categories.
        self.taxonomy_sections.clear();
        self.taxonomy_pending.clear();
        if self
            .ui
            .upgrade()
            .is_some_and(|ui| ui.get_view() == AppView::Browse)
        {
            self.request_taxonomy(self.browse_section.kind());
        }
        if let Some(current) = self.current.clone() {
            self.bus
                .publish(&Message::DetailsRequested { name: current.name });
        }
    }

    pub fn request_home(&mut self) {
        if !self.backend.is_supported() {
            return;
        }
        self.bus.publish(&Message::HomeRequested);
    }

    pub fn open_by_name(&mut self, name: String) {
        // Add-on packages have their own page even when there is no package
        // adapter (apt/dnf): only their JSON is needed.
        let is_script = tux_abi::script::load_all_for(self.backend.kind)
            .iter()
            .any(|l| l.script.id == name);
        if !self.backend.supports(Feature::Details) && !is_script {
            return;
        }
        // An explicit open must not be mistaken for a page refresh whose page
        // was already left.
        self.page_exact_requests.remove(&name);
        self.bus.publish(&Message::ExactRequested { name });
    }

    /// CLI: open one add-on ("script") package by id, title or package name.
    pub fn open_addon_page(&mut self, target: &str) {
        let target = target.trim();
        if target.is_empty() {
            return;
        }
        let lower = target.to_ascii_lowercase();
        let scripts = tux_abi::script::load_all_for_cached(self.backend.kind);
        let found = scripts
            .iter()
            .find(|loaded| loaded.script.id.eq_ignore_ascii_case(target))
            .or_else(|| {
                scripts
                    .iter()
                    .find(|loaded| loaded.script.title.eq_ignore_ascii_case(target))
            })
            .or_else(|| {
                scripts
                    .iter()
                    .find(|loaded| loaded.script.id.to_ascii_lowercase().starts_with(&lower))
            })
            .or_else(|| {
                scripts.iter().find(|loaded| {
                    loaded.script.title.to_ascii_lowercase().contains(&lower)
                })
            });
        if let Some(loaded) = found {
            self.open_package(loaded.script.package(), false);
        } else {
            log::warn!("[ui] no add-on matches {target:?}");
            // A package id may still name a normal package page.
            self.open_by_name(target.to_string());
        }
    }

    /// CLI: open a package page, then continue to its add-ons list.
    pub fn open_package_addons_page(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if !self.backend.supports(Feature::Details) || !self.backend.supports(Feature::Addons) {
            log::warn!("[ui] package add-ons are not supported by this backend");
            return;
        }
        self.pending_addons = Some(name.to_string());
        self.open_by_name(name.to_string());
    }

    /// CLI / file-manager entry point. Canonicalise and validate before any
    /// request reaches a backend; a bad argument still gets an error page.
    pub fn open_local_file_arg(&mut self, arg: &str) {
        let canonical = std::fs::canonicalize(arg);
        let path = canonical
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| arg.to_string());
        let valid = canonical.as_ref().is_ok_and(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| {
                        !name.chars().any(|c| c.is_control() || c == '/' || c == '\\')
                            && self
                                .ui_meta
                                .local_pkg_extensions
                                .iter()
                                .any(|ext| name.strip_suffix(ext).is_some_and(|s| !s.is_empty()))
                    })
                && !p.to_string_lossy().chars().any(|c| c.is_control())
        });
        if !valid {
            self.show_local_page(&path);
            self.set_local_error(format!("Not a local package file: {arg}"));
            return;
        }
        self.open_local_file(path);
    }

    /// Show the file's page at once, then ask the search module for its
    /// read-only metadata. Only pacman/libalpm (install = true) can serve it.
    pub fn open_local_file(&mut self, path: String) {
        self.show_local_page(&path);
        if !self.backend.supports(Feature::Details) || !self.backend.capabilities.install {
            let message = if self.backend.is_supported() {
                self.backend.feature_message(Feature::Install)
            } else {
                self.backend.unsupported_message()
            };
            self.set_local_error(message);
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_local_install_label("Install".into());
        }
        self.set_local_error(String::new());
        self.bus.publish(&Message::LocalPackageRequested { path });
    }

    fn show_local_page(&mut self, path: &str) {
        let name = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Local package")
            .to_string();
        let pkg = Package {
            name,
            repo: "local".into(),
            version: String::new(),
            description: "Reading local package file…".into(),
            ..Default::default()
        };
        self.local_file = Some(path.to_string());
        self.open_package(pkg, false);
    }

    fn set_local_error(&mut self, text: String) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_local_error(text.into());
            ui.set_current_details(UiPackageDetails {
                is_loading: false,
                ..Default::default()
            });
        }
    }

    pub fn start_search(&mut self, raw: &str) {
        let q = raw.trim().to_string();
        self.search_query = q.clone();
        let Some(ui) = self.ui.upgrade() else { return };
        let pkg_ok = self.backend.supports(Feature::Search) || self.backend.supports(Feature::Addons);
        let flatpak_ok = self.flatpak.enabled;
        // Without a package adapter (apt/dnf) search still answers with
        // standalone add-on packages, and Flatpak results when enabled.
        if q.is_empty() || (!pkg_ok && !flatpak_ok) {
            self.search_primary.clear();
            self.search_flatpak.clear();
            self.search_paged.reset(Vec::new());
            self.search.set_vec(Vec::new());
            ui.set_has_more_results(false);
            ui.set_search_busy(false);
            return;
        }
        ui.set_search_busy(true);
        self.search_primary.clear();
        self.search_flatpak.clear();
        if pkg_ok {
            self.bus.publish(&Message::SearchRequested { query: q.clone() });
        }
        if flatpak_ok {
            self.flatpak.search_generation += 1;
            self.bus.publish(&Message::SecondSearchRequested {
                manager: "flatpak".into(),
                query: q,
                generation: self.flatpak.search_generation,
                remote: None,
                scope: None,
            });
        } else {
            self.apply_search_results();
        }
    }

    pub fn more_search(&mut self) {
        self.stats.packages_materialized +=
            push_page(&mut self.search_paged, &self.search, &self.icons, PAGE) as u64;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_has_more_results(self.search_paged.has_more());
        }
    }

    pub fn refresh_installed(&mut self) {
        if !self.backend.supports(Feature::InstalledList) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_installed_loading(false);
            }
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_installed_loading(true);
        }
        self.bus.publish(&Message::InstalledRequested);
    }

    pub fn set_installed_filter(&mut self, filter: &str) {
        self.installed_filter = filter.trim().to_string();
        self.apply_installed_filter();
    }

    /// Installed-tab type chips: 0 All · 1 Add-ons · 2 Non add-ons.
    pub fn set_installed_type_filter(&mut self, filter: i32) {
        self.installed_type_filter = filter.clamp(0, 2);
        self.apply_installed_filter();
    }

    fn apply_installed_filter(&mut self) {
        let needle = normalize(&self.installed_filter);
        let lower = self.installed_filter.to_lowercase();
        let list: Vec<Package> = self
            .installed_all
            .iter()
            .filter(|p| {
                // Installed add-ons are the script packages (`repo == "script"`,
                // see `catalog.installed_addons`); everything else is a real package.
                let type_ok = match self.installed_type_filter {
                    1 => p.repo == "script",
                    2 => p.repo != "script",
                    _ => true,
                };
                type_ok
                    && (needle.is_empty()
                        || normalize(&p.name).contains(&needle)
                        || p.description.to_lowercase().contains(&lower))
            })
            .cloned()
            .collect();
        let total = list.len();
        self.installed_paged.reset(list);
        self.installed.set_vec(Vec::new());
        self.stats.packages_materialized += push_page(
            &mut self.installed_paged,
            &self.installed,
            &self.icons,
            FIRST_PAGE + 25,
        ) as u64;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_installed_total(total as i32);
            ui.set_installed_has_more(self.installed_paged.has_more());
            ui.set_installed_loading(false);
        }
    }

    pub fn more_installed(&mut self) {
        self.stats.packages_materialized += push_page(
            &mut self.installed_paged,
            &self.installed,
            &self.icons,
            PAGE * 3,
        ) as u64;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_installed_has_more(self.installed_paged.has_more());
        }
    }

    pub fn request_updates(&mut self) {
        if !self.backend.supports(Feature::Updates) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_updates_loading(false);
                ui.set_updates_status(self.backend.feature_message(Feature::Updates).into());
            }
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_updates_loading(true);
            ui.set_updates_status("".into());
        }
        self.bus.publish(&Message::UpdatesRequested);
    }

    pub fn tab_changed(&mut self, tab: i32) {
        // Leaving a tab: its list shrinks back to the first page (the data
        // stays in `Paged.all`; "Show more" re-materializes on demand).
        self.trim_paged_models();
        match tab {
            1 => self.request_updates(),
            2 => self.refresh_installed(),
            _ => {}
        }
    }

    /// Shrink every paged model left behind to its first-page size, so its
    /// rows (and the icon copies they hold) are released. The underlying
    /// package lists are kept; the cursor is rewound to match.
    fn trim_paged_models(&mut self) {
        trim_to(&mut self.search_paged, &self.search, FIRST_PAGE);
        trim_to(&mut self.installed_paged, &self.installed, FIRST_PAGE + 25);
        trim_to(&mut self.browse_paged, &self.browse_packages, FIRST_PAGE + 25);
    }

    /// Like [`Self::trim_paged_models`] but spares the grid on screen (its
    /// rows are visible; the governor must never pull them away).
    fn trim_inactive_models(&mut self) {
        let active = self.active_grid();
        if active != Some("search") {
            trim_to(&mut self.search_paged, &self.search, FIRST_PAGE);
        }
        if active != Some("installed") {
            trim_to(&mut self.installed_paged, &self.installed, FIRST_PAGE + 25);
        }
        if active != Some("browse") {
            trim_to(&mut self.browse_paged, &self.browse_packages, FIRST_PAGE + 25);
        }
        if self.current.is_some() {
            // A package page is open: every list is behind it.
            trim_to(&mut self.search_paged, &self.search, FIRST_PAGE);
            trim_to(&mut self.installed_paged, &self.installed, FIRST_PAGE + 25);
            trim_to(&mut self.browse_paged, &self.browse_packages, FIRST_PAGE + 25);
        }
    }

    pub fn open_package(&mut self, pkg: Package, from_history: bool) {
        self.load_package(pkg, from_history, true);
    }

    fn load_package(&mut self, pkg: Package, from_history: bool, switch_view: bool) {
        if self.open_prefixed_if_any(&pkg.name) {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let in_package_view = matches!(ui.get_view(), AppView::Details | AppView::Addons);
        if !from_history {
            self.forward.clear();
            if in_package_view {
                if let Some(cur) = self.current.clone().filter(|c| c.name != pkg.name) {
                    self.push_history(cur);
                }
            } else {
                self.history.clear();
                // Opened from the side menu or the settings pages: Back
                // returns to that page.
                self.return_view = Some(ui.get_view());
            }
        }

        ui.set_current_package(convert::to_ui(&pkg, self.icons.get(&pkg.name)));
        ui.set_current_details(UiPackageDetails {
            is_loading: true,
            ..Default::default()
        });
        ui.set_current_special_case(Default::default());
        ui.set_current_is_flatpak(false);
        ui.set_accent_idx(accent_for(&pkg.name));
        if ui.get_current_install().phase != OpPhase::Running {
            ui.set_current_install(UiInstallState::default());
        }
        let is_script = pkg.repo == "script";
        let is_local = pkg.repo == "local";
        let backend_details = self.backend.supports(Feature::Details);
        self.screenshots.set_vec(Vec::new());
        if is_local {
            // The local file page is filled by LocalPackageReady, not by the
            // normal details / screenshots / icon requests.
            self.suggestions.set_vec(Vec::new());
        } else if is_script {
            self.suggestions.set_vec(Vec::new());
            ui.set_current_script_info(UiScriptInfo::default());
            self.script_page = None;
        } else {
            self.build_suggestions(&pkg);
            if !backend_details {
                ui.set_current_details(UiPackageDetails {
                    is_loading: false,
                    ..Default::default()
                });
            }
        }
        // Add-on packages can have screenshots too (declared in their JSON).
        if (backend_details || is_script) && !is_local {
            self.bus.publish(&Message::ScreenshotsRequested {
                name: pkg.name.clone(),
            });
        }
        if switch_view {
            // Opening a package page: the list left behind shrinks to its
            // first page (data kept in `Paged.all`).
            self.trim_paged_models();
            ui.set_view(AppView::Details);
        }

        let missing = if is_local || self.icons.contains_key(&pkg.name) {
            Vec::new()
        } else {
            vec![pkg.name.clone()]
        };
        self.request_icons(missing);
        if is_script {
            self.bus.publish(&Message::ScriptInfoRequested {
                id: pkg.name.clone(),
            });
        } else if backend_details && !is_local {
            self.bus.publish(&Message::DetailsRequested {
                name: pkg.name.clone(),
            });
            // The engine owns update detection; its exact row carries
            // `installed_version` and `update_available`.
            self.page_exact_requests.insert(pkg.name.clone());
            self.bus.publish(&Message::ExactRequested {
                name: pkg.name.clone(),
            });
        }
        self.current = Some(pkg);
        self.sync_nav();
    }

    /// Tell the window whether a Forward button makes sense.
    fn sync_nav(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_can_forward(!self.forward.is_empty());
        }
    }

    /// Push onto Back history, dropping the oldest beyond [`HISTORY_CAP`]
    /// (the Forward stack keeps its own 50 cap in `back()`).
    fn push_history(&mut self, pkg: Package) {
        self.history.push(pkg);
        while self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
    }

    pub fn back(&mut self) {
        if let Some(cur) = self.current.clone() {
            self.forward.push(cur);
            if self.forward.len() > 50 {
                self.forward.remove(0);
            }
        }
        if let Some(prev) = self.history.pop() {
            self.open_package(prev, true);
        } else {
            // Back to a list: leave only first pages behind in the models.
            self.trim_paged_models();
            let back_to = self.return_view.take().unwrap_or(AppView::Main);
            self.current = None;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_view(back_to);
            }
        }
        self.sync_nav();
    }

    /// Undo a Back: reopen the page that was left.
    pub fn forward(&mut self) {
        let Some(next) = self.forward.pop() else {
            return;
        };
        if let Some(cur) = self.current.clone() {
            self.push_history(cur);
        }
        self.open_package(next, true);
        self.sync_nav();
    }

    /// Finish a `package-addons` deep link: the package page is now current,
    /// so show the same list the "View all" button opens.
    fn apply_pending_addons(&mut self, name: &str) {
        if self.pending_addons.as_deref() != Some(name) {
            return;
        }
        if self.current.as_ref().map(|p| p.name.as_str()) != Some(name) {
            return;
        }
        if !self.backend.supports(Feature::Addons) {
            log::warn!("[ui] add-on packages are not supported by this backend");
            self.pending_addons = None;
            return;
        }
        self.pending_addons = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Addons);
        }
        self.show_addons();
    }

    pub fn show_addons(&mut self) {
        self.addons.set_vec(Vec::new());
        if !self.backend.supports(Feature::Addons) {
            return;
        }
        if let Some(cur) = &self.current {
            self.bus.publish(&Message::AddonsRequested {
                package: cur.name.clone(),
            });
        }
    }

    /// Prefer packages from the same Home shelf, then random others.
    fn build_suggestions(&mut self, pkg: &Package) {
        let mut same: Vec<UiPackage> = Vec::new();
        for m in &self.section_models {
            let r = rows(m);
            if r.iter().any(|x| x.name.as_str() == pkg.name) {
                same = r;
                break;
            }
        }
        let same_names: HashSet<String> = same.iter().map(|x| x.name.to_string()).collect();
        let mut others: Vec<UiPackage> = Vec::new();
        for m in &self.section_models {
            others.extend(rows(m));
        }
        others.extend(rows(&self.search));
        let mut seen: HashSet<String> = HashSet::new();
        others.retain(|x| !same_names.contains(x.name.as_str()) && seen.insert(x.name.to_string()));

        fastrand::shuffle(&mut same);
        fastrand::shuffle(&mut others);
        let picks: Vec<UiPackage> = same
            .into_iter()
            .chain(others)
            .filter(|x| x.name.as_str() != pkg.name)
            .take(SUGGESTION_COUNT)
            .collect();
        self.stats.packages_materialized += picks.len() as u64;
        let missing: Vec<String> = picks
            .iter()
            .filter(|p| !self.icons.contains_key(p.name.as_str()))
            .map(|p| p.name.to_string())
            .collect();
        self.suggestions.set_vec(picks);
        // The whole strip is part of the visible page; it is at most 8 cards.
        self.request_icons(missing);
    }

    // ── transactions ──

    fn begin_operation(&mut self, kind: OpKind, target: &str, deps_ratio: f32) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        if self.script_running || ui.get_current_install().phase == OpPhase::Running {
            return false;
        }
        self.stats.operations_started += 1;
        ui.set_current_install(UiInstallState {
            phase: OpPhase::Running,
            kind,
            success: false,
            progress: 0.0,
            deps_ratio,
            target: target.into(),
        });
        self.console.clear();
        self.console_dirty = true;
        true
    }

    pub fn install_current(&mut self) {
        if !self.backend.supports(Feature::Install) {
            return;
        }
        let Some(pkg) = self.current.clone() else {
            return;
        };
        if pkg.repo.starts_with("flatpak") {
            let scope = if self.flatpak.default_scope == "system" { 1 } else { 0 };
            self.flatpak_install(scope);
            return;
        }
        if pkg.installed {
            return;
        }
        let d = &self.last_details;
        let denom = (d.new_deps + d.app_size) as f32;
        let ratio = if denom > 0.0 {
            d.new_deps as f32 / denom
        } else {
            0.0
        };
        if self.begin_operation(OpKind::Install, &pkg.name, ratio) {
            self.bus
                .publish(&Message::InstallRequested { name: pkg.name });
        }
    }

    /// The Update button of an installed package page. Whether an update
    /// exists is the engine's decision (`Package::update_available`); the UI
    /// only sends the same single-package transaction it uses for installs,
    /// which every supported manager resolves as an upgrade.
    pub fn update_current(&mut self) {
        if !self.backend.supports(Feature::Install) {
            return;
        }
        let Some(pkg) = self.current.clone() else {
            return;
        };
        if pkg.repo.starts_with("flatpak") {
            self.flatpak_update();
            return;
        }
        if !pkg.installed || !pkg.update_available {
            return;
        }
        if self.begin_operation(OpKind::Update, &pkg.name, 0.0) {
            self.bus
                .publish(&Message::InstallRequested { name: pkg.name });
        }
    }

    /// The Install / Reinstall button of a local package file page.
    pub fn install_file_current(&mut self) {
        if !self.backend.capabilities.install {
            return;
        }
        let (Some(path), Some(pkg)) = (self.local_file.clone(), self.current.clone()) else {
            return;
        };
        if self.begin_operation(OpKind::Upgrade, &pkg.name, 0.0) {
            self.bus.publish(&Message::InstallFileRequested { path });
        }
    }

    pub fn remove_current(&mut self, flag: &str) {
        if !self.backend.supports(Feature::Remove) {
            return;
        }
        let (Some(pkg), Some(mode)) = (self.current.clone(), RemoveMode::from_flag(flag)) else {
            return;
        };
        if pkg.repo.starts_with("flatpak") {
            self.flatpak_remove();
            return;
        }
        if self.begin_operation(OpKind::Remove, &pkg.name, 0.0) {
            self.bus.publish(&Message::RemoveRequested {
                name: pkg.name,
                mode,
            });
        }
    }

    /// "Update all" no longer runs `pacman -Syu` blindly: check first whether
    /// installed packages are newer than the repositories. The answer decides
    /// between a plain update and the three-choice dialog.
    pub fn upgrade_all(&mut self) {
        if !self.backend.supports(Feature::Updates)
            || !self.backend.supports(Feature::SystemUpgrade)
        {
            return;
        }
        if self.downgrade_check_pending {
            return;
        }
        let busy = self.script_running
            || self
                .ui
                .upgrade()
                .is_some_and(|ui| ui.get_current_install().phase == OpPhase::Running);
        if busy {
            return;
        }
        self.downgrade_check_pending = true;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_updates_status("Checking installed packages…".into());
        }
        self.bus.publish(&Message::DowngradeCheckRequested);
    }

    /// First choice: update normally (`-Syu`) and keep the newer packages.
    pub fn downgrade_continue(&mut self) {
        if !self.backend.supports(Feature::SystemUpgrade) {
            return;
        }
        self.close_downgrade();
        self.run_system_change(Message::SystemUpgradeRequested);
    }

    /// Second choice: replace every newer package (`-Syuu`).
    pub fn downgrade_all(&mut self) {
        if !self.backend.supports(Feature::Downgrade) {
            return;
        }
        self.close_downgrade();
        self.run_system_change(Message::SystemDowngradeRequested);
    }

    /// Third choice: downgrade only the ticked packages.
    pub fn downgrade_selected(&mut self) {
        if !self.backend.supports(Feature::Downgrade) {
            return;
        }
        let packages: Vec<String> = (0..self.downgrade_rows.row_count())
            .filter(|&i| self.downgrade_checked.get(i).copied().unwrap_or(false))
            .filter_map(|i| self.downgrade_rows.row_data(i))
            .map(|row| row.name.to_string())
            .collect();
        if packages.is_empty() {
            return;
        }
        self.close_downgrade();
        self.run_system_change(Message::DowngradeRequested { packages });
    }

    pub fn downgrade_cancel(&mut self) {
        self.close_downgrade();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_updates_status("".into());
        }
    }

    pub fn downgrade_toggle(&mut self, i: usize) {
        let Some(checked) = self.downgrade_checked.get_mut(i) else {
            return;
        };
        *checked = !*checked;
        let checked = *checked;
        if let Some(mut row) = self.downgrade_rows.row_data(i) {
            row.checked = checked;
            self.downgrade_rows.set_row_data(i, row);
        }
        let count = self.downgrade_checked.iter().filter(|c| **c).count();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_downgrade_selected_count(count as i32);
        }
    }

    fn close_downgrade(&mut self) {
        self.downgrade_check_pending = false;
        self.downgrade_rows.set_vec(Vec::new());
        self.downgrade_checked.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_downgrade_open(false);
            ui.set_downgrade_selecting(false);
            ui.set_downgrade_selected_count(0);
        }
    }

    fn run_system_change(&mut self, msg: Message) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_updates_status("".into());
        }
        if self.begin_operation(OpKind::Upgrade, "@upgrade", 0.0) {
            self.bus.publish(&msg);
        }
    }

    pub fn clear_icon_cache(&mut self) {
        self.bus.publish(&Message::ClearIconCache);
    }

    // ── covers ──

    fn load_cover_image(&mut self, path: &str) -> Image {
        if let Some(cached) = self.cover_image_cache.get(path) {
            return cached.clone();
        }
        let img = Image::load_from_path(Path::new(path)).unwrap_or_default();
        self.cover_image_cache.insert(path.to_string(), img.clone());
        img
    }

    fn rebuild_featured(&mut self) {
        if self.featured_packages.is_empty() {
            return;
        }
        let pkgs = self.featured_packages.clone();
        let covers = self.covers.clone();
        let mut rows = Vec::with_capacity(pkgs.len());
        let mut slots = Vec::with_capacity(pkgs.len());
        let mut missing_icons = Vec::new();
        for p in &pkgs {
            let images: Vec<String> = covers
                .iter()
                .find(|c| cover_matches(&c.name, &p.name))
                .map(|c| c.images.clone())
                .unwrap_or_default();
            let banner = images
                .first()
                .map(|path| self.load_cover_image(path))
                .unwrap_or_default();
            let icon = self.icons.get(&p.name);
            if icon.is_none() {
                missing_icons.push(p.name.clone());
            }
            rows.push(UiFeaturedItem {
                pkg: convert::to_ui(p, icon),
                banner,
            });
            slots.push(FeaturedSlot { images, img_idx: 0 });
        }
        self.featured_slots = slots;
        self.featured.set_vec(rows);
        self.request_icons(missing_icons);
    }

    pub fn tick_featured_covers(&mut self) {
        let mut updates: Vec<(usize, String)> = Vec::new();
        for (idx, slot) in self.featured_slots.iter_mut().enumerate() {
            if slot.images.len() <= 1 {
                continue;
            }
            slot.img_idx = (slot.img_idx + 1) % slot.images.len();
            updates.push((idx, slot.images[slot.img_idx].clone()));
        }
        for (idx, path) in updates {
            let banner = self.load_cover_image(&path);
            if let Some(mut item) = self.featured.row_data(idx) {
                item.banner = banner;
                self.featured.set_row_data(idx, item);
            }
        }
    }

    fn show_cover(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(cover) = self.covers.get(self.cover_idx) else {
            ui.set_cover_count(0);
            return;
        };
        // Only the visible cover is ever decoded. A remote cover that has not
        // been downloaded yet shows a placeholder and asks for its pictures
        // now that it is on screen.
        let image = match cover
            .images
            .get(fastrand::usize(..cover.images.len().max(1)))
        {
            Some(pick) => {
                self.stats.covers_shown += 1;
                Image::load_from_path(Path::new(pick)).unwrap_or_default()
            }
            None => {
                self.bus.publish(&Message::CoverImagesRequested {
                    name: cover.name.clone(),
                });
                Image::default()
            }
        };
        ui.set_cover_name(prettify_name(&cover.name).as_str().into());
        ui.set_cover_image(image);
        ui.set_cover_count(self.covers.len() as i32);
    }

    pub fn step_cover(&mut self, forward: bool) {
        let n = self.covers.len();
        if n == 0 {
            return;
        }
        self.cover_idx = if forward {
            (self.cover_idx + 1) % n
        } else {
            (self.cover_idx + n - 1) % n
        };
        self.show_cover();
    }

    pub fn open_cover(&mut self) {
        if let Some(cover) = self.covers.get(self.cover_idx) {
            let name = cover_package(&cover.name).to_string();
            // An explicit open wins over a stale page-refresh request.
            self.page_exact_requests.remove(&name);
            self.bus.publish(&Message::ExactRequested { name });
        }
    }
}

/// May Continue be enabled for this text right now? The declarative rules
/// must accept it ([`InputRules::accepts`], which also accepts the empty
/// answer of a `skippable` field) and — when the field carries a `validate`
/// command — the engine must have accepted *this exact text* (`verified`
/// is cleared on every edit). A value that was valid before an edit never
/// counts again.
fn input_valid_now(rules: &InputRules, has_validate: bool, verified: bool, text: &str) -> bool {
    if !rules.accepts(text) {
        return false;
    }
    if rules.skippable && rules.is_blank(text) {
        return true;
    }
    !has_validate || verified
}

/// `2026-11-03` from Unix seconds (UTC), without a date library.
fn ymd(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod lazy_tests {
    use super::*;

    fn model(names: &[&str]) -> VecModel<UiPackage> {
        VecModel::from(
            names
                .iter()
                .map(|n| UiPackage {
                    name: (*n).into(),
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn visible_range_is_clamped_to_the_model() {
        let m = model(&["a", "b", "c"]);
        assert_eq!(names_in_range(&m, 1, 2), ["b", "c"]);
        assert_eq!(names_in_range(&m, -5, 0), ["a"]);
        assert_eq!(names_in_range(&m, 2, 99), ["c"]);
        assert!(names_in_range(&m, 3, 4).is_empty());
        assert!(names_in_range(&m, 2, 1).is_empty());
        assert!(names_in_range(&model(&[]), 0, 10).is_empty());
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use tux_abi::script::InputKind;

    #[test]
    fn edited_to_invalid_text_blocks_continue() {
        // A path field (existence required, as by default) that accepted a
        // picked .jpg…
        let picked = std::env::temp_dir().join("tux-ui-picked-test.jpg");
        std::fs::write(&picked, "x").unwrap();
        let picked = picked.to_string_lossy().into_owned();
        let rules = InputRules {
            kind: InputKind::Path,
            required: true,
            must_exist: true,
            allow_extensions: vec![".jpg".into()],
            ..Default::default()
        };
        assert!(input_valid_now(&rules, false, false, &picked));
        // …edited afterwards: the current text is judged, not the pick —
        // wrong extension, and a right-extension path that does not exist,
        // both block.
        assert!(!input_valid_now(&rules, false, false, &picked.replace(".jpg", ".png")));
        assert!(!input_valid_now(&rules, false, false, "/definitely/not/here.jpg"));
        assert!(!input_valid_now(&rules, false, false, ""));
        let _ = std::fs::remove_file(&picked);
    }

    #[test]
    fn validate_command_verdict_is_required_and_cleared_on_edit() {
        let rules = InputRules {
            kind: InputKind::Text,
            required: true,
            starts_with: Some("hey-".into()),
            ..Default::default()
        };
        // Declaratively fine but the engine has not accepted this text.
        assert!(!input_valid_now(&rules, true, false, "hey-you"));
        assert!(input_valid_now(&rules, true, true, "hey-you"));
        // An edit clears `verified` (see script_input_edited): blocked again.
        assert!(!input_valid_now(&rules, true, false, "hey-you2"));
        assert!(!input_valid_now(&rules, true, true, "yo"));
    }

    #[test]
    fn skippable_blank_passes_but_filled_text_must_validate() {
        let rules = InputRules {
            kind: InputKind::Text,
            required: true,
            skippable: true,
            exact_match: vec!["blue".into()],
            ..Default::default()
        };
        assert!(input_valid_now(&rules, true, false, ""), "empty = skipped, no script check needed");
        assert!(!input_valid_now(&rules, false, false, "green"), "filled wrongly is still refused");
        assert!(input_valid_now(&rules, false, false, "blue"));
    }
}

#[cfg(test)]
mod taxonomy_match_tests {
    use super::{select_taxonomy_entry, TaxonomyEntry};

    fn entry(id: &str, title: &str, depth: u32, expandable: bool, parent: &str) -> TaxonomyEntry {
        TaxonomyEntry {
            id: id.into(),
            title: title.into(),
            depth,
            expandable,
            parent: parent.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_real_group_wins_over_its_family_wrapper() {
        let rows = vec![
            entry("gnome", "GNOME", 0, true, ""),
            entry("gnome", "gnome", 1, false, "gnome"),
            entry("gnome-extra", "gnome-extra", 1, false, "gnome"),
        ];
        let found = select_taxonomy_entry(&rows, "GNOME").expect("match");
        assert!(!found.expandable);
        assert_eq!(found.depth, 1);
    }

    #[test]
    fn title_and_id_are_both_matched_case_insensitively() {
        let rows = vec![entry("addon:artcraft", "ArtCraft", 0, false, "")];
        assert_eq!(
            select_taxonomy_entry(&rows, "artcraft").map(|e| e.id.as_str()),
            Some("addon:artcraft")
        );
        assert_eq!(
            select_taxonomy_entry(&rows, "ArtCraft").map(|e| e.id.as_str()),
            Some("addon:artcraft")
        );
    }

    #[test]
    fn only_a_family_remains_selectable_when_it_has_no_base_group() {
        let rows = vec![entry("kf", "KDE Frameworks", 0, true, "")];
        let found = select_taxonomy_entry(&rows, "KDE Frameworks").expect("match");
        assert!(found.expandable);
    }
}

#[cfg(test)]
mod date_tests {
    use super::ymd;

    #[test]
    fn civil_dates() {
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(1_000_000_000), "2001-09-09");
        assert_eq!(ymd(1_793_664_000), "2026-11-03");
    }
}

#[cfg(test)]
mod update_tests {
    use super::{update_version, ScriptInfo, ScriptValues, ValuesState};

    fn installed(version: &str) -> ScriptInfo {
        ScriptInfo {
            installed: true,
            installed_version: version.into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_strictly_newer_version_is_an_update() {
        // A written version keeps the old behaviour: compare it directly.
        let mut info = installed("1.2");
        info.version = "1.3".into();
        assert_eq!(update_version(&info, &ScriptValues::default(), ValuesState::Static).as_deref(), Some("1.3"));
        info.version = "1.2".into();
        assert_eq!(update_version(&info, &ScriptValues::default(), ValuesState::Static), None);
        info.version = "1.1".into();
        assert_eq!(update_version(&info, &ScriptValues::default(), ValuesState::Static), None);
    }

    #[test]
    fn a_dynamic_version_is_used_only_after_its_command_ran() {
        let mut info = installed("1.2");
        info.version_dynamic = true;
        // The command has not produced a value yet: keep "Run again".
        assert_eq!(update_version(&info, &ScriptValues::default(), ValuesState::Static), None);
        assert_eq!(update_version(&info, &ScriptValues::default(), ValuesState::Calculating), None);
        let values = ScriptValues { version: Some("1.3".into()), ..Default::default() };
        assert_eq!(update_version(&info, &values, ValuesState::Done).as_deref(), Some("1.3"));
        // A script that is not installed never shows Update.
        info.installed = false;
        assert_eq!(update_version(&info, &values, ValuesState::Done), None);
        // An empty install record cannot be compared.
        let mut unknown = installed("");
        unknown.version = "1.3".into();
        assert_eq!(update_version(&unknown, &ScriptValues::default(), ValuesState::Static), None);
    }
}
