//! The one vocabulary every module speaks.
//!
//! Naming convention: `XxxRequested` flows *towards* a backend module,
//! `XxxReady` / `Operation*` flows back to whoever is listening (normally the
//! UI, but any module may listen — e.g. the installer overhears
//! [`Message::DetailsReady`] to learn package sizes for its progress bar).

use crate::backend::{BackendKind, Feature};
use crate::engine::Engine;
use crate::script::{ButtonStyle, InputRules, Tone};
use crate::second_package_manager::{
    SecondInstallOptions, SecondLocalFile, SecondManagerError, SecondPackageDetails,
    SecondPackageScope, SecondPackageTarget, SecondRemote, SecondRemoveOptions, SecondUpdate,
};
use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

// ───────────────────────────── data types ─────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    /// Human title. Empty for pacman packages (the UI derives one from the
    /// name); set for scripts, whose `name` is the script id.
    #[serde(default)]
    pub title: String,
    pub repo: String,
    /// Repository version for packages that are available to install, or the
    /// local version for foreign / repository-less packages.
    pub version: String,
    pub description: String,
    pub installed: bool,
    /// Version found in the local database; empty when the package is not
    /// installed or the backend cannot read it.
    #[serde(default)]
    pub installed_version: String,
    /// The backend compared `version` with `installed_version` using its own
    /// package-manager rules and found a strictly newer candidate. The UI
    /// only renders this flag; it never compares versions itself.
    #[serde(default)]
    pub update_available: bool,
}

impl Package {
    /// Record the installed copy while a backend builds a query answer.
    /// `update_available` is the verdict of the backend's own version
    /// comparator; a missing installed copy or a placeholder candidate
    /// version always means "no update".
    pub fn set_installed_version(
        &mut self,
        installed_version: impl Into<String>,
        update_available: bool,
    ) {
        self.installed_version = installed_version.into();
        let candidate_is_real = !self.version.is_empty() && self.version != "unknown";
        self.update_available =
            update_available && !self.installed_version.is_empty() && candidate_is_real;
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependency {
    pub name: String,
    pub size_bytes: u64,
    pub installed: bool,
}

/// One direct dependency of a meta package, resolved to a real package.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaMember {
    pub name: String,
    pub repo: String,
    pub version: String,
    pub description: String,
    pub installed: bool,
    pub installed_size: u64,
    /// What the plan would download for this member (0 when already installed).
    pub download_size: u64,
    pub will_install: bool,
}

/// Real transaction plan from pacman's own resolver.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageDetails {
    /// Installed size of the package itself.
    pub app_size: u64,
    /// Dependencies of the plan that are already on disk.
    pub installed_deps: u64,
    /// Dependencies that still have to be installed.
    pub new_deps: u64,
    pub total_download: u64,
    pub total_installed: u64,
    pub net_upgrade: u64,
    /// Installed first, then new ones.
    pub dependencies: Vec<Dependency>,
    /// `false` when pacman could not produce a plan (AUR / foreign package…).
    pub plan_ok: bool,
    /// True for a dependency-only package (base-devel, base, *-meta…).
    #[serde(default)]
    pub is_meta: bool,
    /// Direct `Depends On` members, resolved to real packages (first level
    /// only, not the whole tree). Empty for ordinary packages.
    #[serde(default)]
    pub members: Vec<MetaMember>,
}

impl PackageDetails {
    pub fn total_footprint(&self) -> u64 {
        self.app_size + self.installed_deps + self.new_deps
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Addon {
    pub label: String,
    pub package: String,
}

/// Addons / language packs attached to a package, and the reverse link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecialCase {
    /// `"Language Packs"` or `"Addons"` (empty when only `addon_for` is set).
    pub kind: String,
    pub items: Vec<Addon>,
    /// The parent package when the viewed package is itself an addon.
    pub addon_for: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub title: String,
    pub packages: Vec<Package>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    pub name: String,
    pub images: Vec<String>,
}

/// One row of the Categories / Groups / Repositories pages of the side menu.
///
/// Nothing about a repo, a group or a category is hardcoded: the rows are
/// discovered at runtime from `pacman.conf`, the sync/local databases and the
/// AppStream data on the machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxonomyEntry {
    /// Repo name, group name or category id. Stable inside one taxonomy.
    pub id: String,
    pub title: String,
    /// Small line under the title, already formatted and translated by the
    /// module that discovered the data ("2048 packages · 231 installed").
    pub subtitle: String,
    /// Short pill text: "Official", "Third-party", "Local only", "Family"…
    pub badge: String,
    pub packages: usize,
    pub installed: usize,
    /// Icon-theme name to ask the thumbnail module for ("" = show a letter).
    pub icon: String,
    /// 0 = top level, 1 = a member group of a collapsed family.
    pub depth: u32,
    /// Group families: the family key this row belongs to ("" = top level).
    pub parent: String,
    /// A collapsed family: clicking the row expands its member groups.
    pub expandable: bool,
}

/// Which discovery a package list belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaxonomyKind {
    Category,
    Group,
    Repository,
}

/// Everything the side menu needs, discovered in one pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taxonomy {
    /// In `pacman.conf` order, never sorted A-Z.
    pub repositories: Vec<TaxonomyEntry>,
    /// Byte order (C locale), related groups collapsed into families.
    pub groups: Vec<TaxonomyEntry>,
    /// AppStream category tree order (top level, then its children), "Other"
    /// last.
    pub categories: Vec<TaxonomyEntry>,
    /// Raw AppStream category ids that exist here and how many components use
    /// each one (proof that nothing is hardcoded; used by `--dump-taxonomy`).
    pub raw_categories: Vec<(String, usize)>,
    /// Where the category tree came from: `"libappstream"` or `"raw-ids"`.
    pub category_source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateEntry {
    pub name: String,
    pub old_version: String,
    pub new_version: String,
}

/// An installed package whose local version is **newer** than the version in
/// its sync repository (the `warning: package: local (x) is newer than repo
/// (y)` situation). Downgrading such a package is optional: a normal
/// `pacman -Syu` keeps it, while `pacman -Syuu` replaces it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DowngradeEntry {
    pub name: String,
    /// Sync repository that still carries an older version.
    pub repo: String,
    pub local_version: String,
    pub repo_version: String,
}

/// The five uninstall flavours offered by the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoveMode {
    Basic,
    Reset,
    Clean,
    Force,
    Complete,
}

impl RemoveMode {
    pub fn flag(self) -> &'static str {
        match self {
            RemoveMode::Basic => "-R",
            RemoveMode::Reset => "-Rn",
            RemoveMode::Clean => "-Rs",
            RemoveMode::Force => "-Rdd",
            RemoveMode::Complete => "-Rns",
        }
    }

    pub fn from_flag(flag: &str) -> Option<Self> {
        Some(match flag {
            "-R" | "basic" => RemoveMode::Basic,
            "-Rn" | "reset" => RemoveMode::Reset,
            "-Rs" | "clean" => RemoveMode::Clean,
            "-Rdd" | "force" => RemoveMode::Force,
            "-Rns" | "complete" => RemoveMode::Complete,
            _ => return None,
        })
    }
}

/// A privileged pacman transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Install { name: String },
    Remove { name: String, mode: RemoveMode },
    /// `pacman -Syu`: upgrade, keeping newer local packages.
    SystemUpgrade,
    /// `pacman -Syuu`: upgrade and downgrade every newer local package.
    SystemDowngrade,
    /// Downgrade only these packages to their sync-repository versions.
    Downgrade { packages: Vec<String> },
    /// Install a local `.pkg.tar.*` file (`pacman -U`).
    InstallFile { path: String },
}

impl Operation {
    /// Is this a system-wide update or downgrade (the "Updates" tab flow)?
    pub fn is_system_change(&self) -> bool {
        matches!(
            self,
            Operation::SystemUpgrade
                | Operation::SystemDowngrade
                | Operation::Downgrade { .. }
        )
    }
}

/// What the script's own page shows (besides title / description / version).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptInfo {
    pub author: String,
    /// Found in the user's own config directory (not shipped with the store).
    pub user_script: bool,
    /// Number of commands that ask for administrator rights.
    pub root_commands: usize,
    pub path: String,
    /// Written values; `None` when absent or computed by a command.
    pub download_mb: Option<u64>,
    pub extracted_mb: Option<u64>,
    pub installed_mb: Option<u64>,
    pub note: String,
    /// Written version ("" when absent or computed by a command).
    pub version: String,
    pub version_dynamic: bool,
    pub download_dynamic: bool,
    pub extracted_dynamic: bool,
    pub installed_dynamic: bool,
    /// The values come from commands of a script that is not shipped with
    /// the store: they only run after the user asks.
    pub needs_confirm: bool,
    /// Free bytes on `/` right now (0 = unknown).
    pub free_bytes: u64,
    // ── install record ──
    pub installed: bool,
    pub installed_version: String,
    pub installed_at: u64,
    pub can_uninstall: bool,
}

/// Values computed by the commands of a script.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptValues {
    pub version: Option<String>,
    pub download_mb: Option<u64>,
    pub extracted_mb: Option<u64>,
    pub installed_mb: Option<u64>,
}

/// One selectable row of a `choice` screen, already resolved (variables
/// interpolated, conditional notes applied).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptOptionView {
    pub label: String,
    pub hint: String,
    /// Key to ask the thumbnail module for this option's picture
    /// (`IconRequested { name: icon }`); empty = the option has no picture.
    #[serde(default)]
    pub icon: String,
    /// Ticked from the start (only used by `multiple` choices).
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptButtonView {
    pub label: String,
    pub style: ButtonStyle,
    /// Disabled until a choice option is selected.
    pub needs_selection: bool,
}

/// The text box of a `text_input` / `path_picker` screen: its starting value,
/// hint and the declarative [`InputRules`] (so the UI can validate while the
/// user types, with the same code the engine re-checks on Continue). `error`
/// is a refusal from the engine (a rule, or the field's `validate` command)
/// that the user must correct before the script goes on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptInputView {
    #[serde(default)]
    pub rules: InputRules,
    /// Text to start from (the author's `default`, or the rejected attempt
    /// when the screen is shown again after a refusal).
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub error: String,
    /// The field has a `validate` command: the UI asks the engine to run it
    /// for the *current* text (see `ScriptInputEdited`) whenever it changes,
    /// and Continue stays disabled until it passes.
    #[serde(default)]
    pub has_validate: bool,
    /// The engine has run that command on exactly `value` and it accepted
    /// (always true when there is no command). After any edit it is false
    /// again until the engine answers.
    #[serde(default)]
    pub verified: bool,
}

/// Everything the UI needs to draw the current screen of a running script.
/// The UI is deliberately dumb: it renders this and reports button clicks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptViewData {
    pub script_id: String,
    pub script_title: String,
    /// Increases with every screen; actions for an older screen are ignored.
    pub seq: u64,
    pub title: String,
    pub message: String,
    pub tone: Tone,
    pub options: Vec<ScriptOptionView>,
    pub preselected: Option<usize>,
    /// The options are check boxes (any number can be ticked) instead of
    /// radio buttons (exactly one).
    #[serde(default)]
    pub multi: bool,
    /// For `multi`: how many options must be ticked before "Continue" works.
    #[serde(default)]
    pub min_select: u32,
    pub buttons: Vec<ScriptButtonView>,
    /// A command is running: no buttons, progress bar instead.
    pub busy: bool,
    /// The script's `top_button`: text of the link button in the window's
    /// top-right corner. Empty = no button.
    #[serde(default)]
    pub link_label: String,
    /// Where that button leads (`http(s)://` only; already validated).
    #[serde(default)]
    pub link_url: String,
    /// The text box of a `text_input` / `path_picker` screen; `None` on every
    /// other screen.
    #[serde(default)]
    pub input: Option<ScriptInputView>,
}

// ───────────────────────────── the bus message ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Message {
    // ── lifecycle ──
    /// UI window exists. A lifecycle signal only: backends must not start
    /// expensive work (icon theme indexes, taxonomy, prefetch) at this point.
    UiReady,
    /// The user picked another package-manager engine. Everything that talks
    /// to pacman must switch to it and drop its caches.
    EngineChanged {
        /// Legacy two-value form (Direct/Libalpm). Kept so older senders keep
        /// working; receivers prefer `engine_id` when it is not empty.
        #[serde(default)]
        engine: Engine,
        /// Stable id of the chosen engine (an `EngineOption::id`).
        #[serde(default)]
        engine_id: String,
    },
    /// A short, non-blocking note for the UI: an invalid backend override,
    /// an unavailable engine, or a detected manager without a package adapter.
    Notice {
        text: String,
    },
    /// Periodic memory report from the UI: the process's resident set size
    /// in kB and the configured budget in kB. Modules treat this as pressure:
    /// when `rss_kb` exceeds `budget_kb` they may shed caches safely
    /// (re-fetchable, never what is on screen).
    MemoryTick {
        rss_kb: u64,
        budget_kb: u64,
    },

    // ── requests (UI → backends) ──
    HomeRequested,
    SearchRequested {
        query: String,
    },
    DetailsRequested {
        name: String,
    },
    ExactRequested {
        name: String,
    },
    /// Read metadata from a local `.pkg.tar.*` file (no install).
    LocalPackageRequested {
        path: String,
    },
    AddonsRequested {
        package: String,
    },
    InstalledRequested,
    UpdatesRequested,
    /// Before a system update, ask which installed packages are newer than
    /// their repository versions (the ones `-Syu` would keep and `-Syuu`
    /// would downgrade).
    DowngradeCheckRequested,
    CoversRequested,
    /// Download the remote pictures of *one* cover that is on screen now.
    CoverImagesRequested {
        name: String,
    },
    /// Discover repositories, groups and AppStream categories (side menu).
    /// Kept for callers that really want every section at once; the UI asks
    /// for one section with `TaxonomySectionRequested` instead.
    TaxonomyRequested,
    /// Discover one section only (the page the user just opened).
    TaxonomySectionRequested {
        kind: TaxonomyKind,
    },
    /// List every package of one repo / group / category, installed or not.
    TaxonomyPackagesRequested {
        kind: TaxonomyKind,
        id: String,
    },
    IconRequested {
        name: String,
        size: u32,
    },
    ClearIconCache,
    /// Ask for the screenshots of a package (`<data root>/screenshots/<name>/`).
    ScreenshotsRequested {
        name: String,
    },
    InstallRequested {
        name: String,
    },
    /// Install the local package file already shown on the details page.
    InstallFileRequested {
        path: String,
    },
    RemoveRequested {
        name: String,
        mode: RemoveMode,
    },
    SystemUpgradeRequested,
    /// Upgrade and downgrade every newer local package (`pacman -Syuu`).
    SystemDowngradeRequested,
    /// Downgrade only the named packages to their repository versions.
    DowngradeRequested {
        packages: Vec<String>,
    },
    /// Ask for the details of a script (its page).
    ScriptInfoRequested {
        id: String,
    },
    /// Run the commands that compute the version and sizes of a script.
    /// `confirmed`: the user asked (required for scripts from the user's own folder).
    ScriptEvalRequested {
        id: String,
        confirmed: bool,
    },
    /// Start the uninstall flow of an installed add-on package.
    ScriptUninstallRequested {
        id: String,
    },
    /// Update an installed add-on package to `version` (the version the page
    /// showed as newer). The engine uses it when the update flow finishes, so
    /// the install record is left with the version that was actually installed.
    ScriptUpdateRequested {
        id: String,
        #[serde(default)]
        version: String,
    },
    /// Start the interactive script with this id.
    ScriptStartRequested {
        id: String,
    },
    /// A button was pressed on screen `seq` (`selected` = the chosen option of
    /// a radio list, `checked` = the ticked options of a check-box list,
    /// `text` = what is in the text box of a `text_input` / `path_picker`).
    ScriptAction {
        seq: u64,
        button: usize,
        selected: Option<usize>,
        #[serde(default)]
        checked: Vec<usize>,
        #[serde(default)]
        text: String,
    },
    /// The text of a `text_input` / `path_picker` box on screen `seq` just
    /// changed (a keystroke, a paste, or a dialog pick). The script engine
    /// re-validates this *current* value — declarative rules plus the field's
    /// optional `validate` command — and answers by publishing the screen
    /// again with `ScriptInputView.verified` / `.error` corrected, so
    /// Continue can never be enabled for a stale, previously-valid value.
    ScriptInputEdited {
        seq: u64,
        text: String,
    },

    // ── answers (backends → UI) ──
    HomeReady {
        sections: Vec<Section>,
    },
    SearchResults {
        query: String,
        packages: Vec<Package>,
    },
    DetailsReady {
        name: String,
        details: PackageDetails,
        special: Option<SpecialCase>,
    },
    ExactReady {
        package: Package,
    },
    /// Answer to `LocalPackageRequested`; `error` is set instead of crashing
    /// when the file cannot be read. `reinstall` means the same version is
    /// already in the local database.
    LocalPackageReady {
        path: String,
        package: Package,
        details: PackageDetails,
        error: Option<String>,
        #[serde(default)]
        reinstall: bool,
    },
    AddonsReady {
        package: String,
        packages: Vec<Package>,
    },
    InstalledReady {
        packages: Vec<Package>,
    },
    UpdatesReady {
        updates: Vec<UpdateEntry>,
        error: Option<String>,
    },
    /// Answer to `DowngradeCheckRequested`; an empty list means a plain
    /// `-Syu` is safe and no dialog is needed.
    DowngradeCheckReady {
        packages: Vec<DowngradeEntry>,
        error: Option<String>,
    },
    CoversReady {
        covers: Vec<Cover>,
    },
    /// A backend was asked for a feature it does not implement. No other answer
    /// for that request will follow.
    Unsupported {
        backend: BackendKind,
        feature: Feature,
    },
    /// Remote pictures of one cover, after a `CoverImagesRequested`.
    CoverImagesReady {
        name: String,
        images: Vec<String>,
    },
    TaxonomyReady {
        taxonomy: Taxonomy,
    },
    /// One section of the side menu (empty `entries` when nothing was found).
    TaxonomySectionReady {
        kind: TaxonomyKind,
        entries: Vec<TaxonomyEntry>,
    },
    /// The complete list of one entry (no filtering, installed or not).
    TaxonomyPackagesReady {
        kind: TaxonomyKind,
        id: String,
        title: String,
        subtitle: String,
        packages: Vec<Package>,
    },
    IconReady {
        name: String,
        path: String,
    },
    IconFailed {
        name: String,
    },
    IconCacheCleared {
        removed: u32,
    },
    /// Image files (absolute paths, in display order). May be sent several
    /// times for one package while Flathub downloads are still running; each
    /// message holds the complete list so far.
    ScreenshotsReady {
        name: String,
        images: Vec<String>,
    },

    // ── transaction progress (installer → everyone) ──
    OperationStarted {
        op: Operation,
    },
    OperationOutput {
        text: String,
    },
    OperationProgress {
        fraction: f64,
    },
    OperationFinished {
        op: Operation,
        success: bool,
        exit_code: i32,
    },

    ScriptInfoReady {
        id: String,
        info: Option<ScriptInfo>,
    },
    ScriptValuesReady {
        id: String,
        values: ScriptValues,
    },

    // ── interactive scripts (script engine → UI) ──
    ScriptView {
        view: ScriptViewData,
    },
    ScriptOutput {
        text: String,
    },
    ScriptProgress {
        fraction: f64,
        label: String,
    },
    ScriptEnded {
        id: String,
        success: bool,
    },

    // ── secondary package managers (Flatpak, …) ──
    SecondSearchRequested {
        manager: String,
        query: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        remote: Option<String>,
        #[serde(default)]
        scope: Option<SecondPackageScope>,
    },
    SecondSearchReady {
        manager: String,
        query: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        packages: Vec<Package>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondDiscoverRequested {
        manager: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        remote: Option<String>,
    },
    SecondDiscoverReady {
        manager: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        packages: Vec<Package>,
        #[serde(default)]
        categories: Vec<(String, usize)>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondDetailsRequested {
        manager: String,
        target: SecondPackageTarget,
        #[serde(default)]
        generation: u64,
    },
    SecondDetailsReady {
        manager: String,
        target: SecondPackageTarget,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        details: Option<SecondPackageDetails>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondInstalledRequested {
        manager: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        include_runtimes: bool,
    },
    SecondInstalledReady {
        manager: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        packages: Vec<Package>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondUpdatesRequested {
        manager: String,
        #[serde(default)]
        generation: u64,
    },
    SecondUpdatesReady {
        manager: String,
        #[serde(default)]
        generation: u64,
        #[serde(default)]
        updates: Vec<SecondUpdate>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondAddonsRequested {
        manager: String,
        target: SecondPackageTarget,
    },
    SecondAddonsReady {
        manager: String,
        target: SecondPackageTarget,
        #[serde(default)]
        packages: Vec<Package>,
    },
    SecondRemotesRequested {
        manager: String,
    },
    SecondRemotesReady {
        manager: String,
        #[serde(default)]
        remotes: Vec<SecondRemote>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondStatusRequested {
        manager: String,
        #[serde(default)]
        refresh: bool,
    },
    SecondStatusReady {
        manager: String,
        available: bool,
        implemented: bool,
        enabled: bool,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondLocalFileRequested {
        manager: String,
        path: String,
    },
    SecondLocalFileReady {
        manager: String,
        preview: SecondLocalFile,
    },
    SecondUnusedRequested {
        manager: String,
        scope: SecondPackageScope,
    },
    SecondUnusedReady {
        manager: String,
        scope: SecondPackageScope,
        #[serde(default)]
        refs: Vec<SecondPackageTarget>,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },

    // ── secondary icons & screenshots (source-keyed cache) ──
    SecondIconRequested {
        manager: String,
        key: String,
        native_id: String,
        #[serde(default)]
        icon_name: Option<String>,
        #[serde(default)]
        icon_url: Option<String>,
        #[serde(default)]
        local_icon_paths: Vec<String>,
        #[serde(default)]
        size: u32,
    },
    SecondIconReady {
        manager: String,
        key: String,
        path: String,
    },
    SecondIconFailed {
        manager: String,
        key: String,
    },
    SecondScreenshotsRequested {
        manager: String,
        key: String,
        native_id: String,
        #[serde(default)]
        urls: Vec<String>,
    },
    SecondScreenshotsReady {
        manager: String,
        key: String,
        #[serde(default)]
        images: Vec<String>,
    },

    // ── secondary transactions (UI → install) and events ──
    SecondInstallRequested {
        manager: String,
        request: SecondPackageTarget,
        #[serde(default)]
        options: SecondInstallOptions,
    },
    SecondRemoveRequested {
        manager: String,
        target: SecondPackageTarget,
        #[serde(default)]
        options: SecondRemoveOptions,
    },
    SecondUpdateRequested {
        manager: String,
        target: SecondPackageTarget,
    },
    SecondUpgradeRequested {
        manager: String,
        #[serde(default)]
        scope: Option<SecondPackageScope>,
    },
    SecondRefreshCatalogsRequested {
        manager: String,
        #[serde(default)]
        scope: Option<SecondPackageScope>,
    },
    SecondRemoteAddRequested {
        manager: String,
        name: String,
        url: String,
        scope: SecondPackageScope,
        #[serde(default = "default_true")]
        gpg_verify: bool,
    },
    SecondRemoteRemoveRequested {
        manager: String,
        name: String,
        scope: SecondPackageScope,
        #[serde(default)]
        force: bool,
    },
    SecondRemoteModifyUrlRequested {
        manager: String,
        name: String,
        new_url: String,
        scope: SecondPackageScope,
    },
    SecondRemoteModifyRequested {
        manager: String,
        name: String,
        #[serde(default)]
        new_name: String,
        #[serde(default)]
        new_url: String,
        #[serde(default)]
        gpg_verify: Option<bool>,
        scope: SecondPackageScope,
    },
    SecondLocalInstallRequested {
        manager: String,
        path: String,
        #[serde(default)]
        options: SecondInstallOptions,
    },
    SecondRepairRequested {
        manager: String,
        scope: SecondPackageScope,
    },
    SecondCleanupRequested {
        manager: String,
        scope: SecondPackageScope,
    },
    SecondRunRequested {
        manager: String,
        target: SecondPackageTarget,
    },
    SecondKillRequested {
        manager: String,
        target: SecondPackageTarget,
    },
    SecondCancelRequested {
        operation_id: u64,
    },
    SecondOperationStarted {
        manager: String,
        operation_id: u64,
        action: String,
        target: String,
        #[serde(default)]
        scope: Option<SecondPackageScope>,
    },
    SecondOperationOutput {
        manager: String,
        operation_id: u64,
        text: String,
    },
    SecondOperationProgress {
        manager: String,
        operation_id: u64,
        fraction: f64,
    },
    SecondOperationFinished {
        manager: String,
        operation_id: u64,
        action: String,
        target: String,
        success: bool,
        exit_code: i32,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
    SecondLaunchFinished {
        manager: String,
        target: SecondPackageTarget,
        action: String,
        success: bool,
        #[serde(default)]
        error: Option<SecondManagerError>,
    },
}

impl Message {
    /// Build `EngineChanged` from an engine id, filling the legacy field too.
    pub fn engine_changed(engine_id: &str) -> Message {
        Message::EngineChanged {
            engine: Engine::from_key(engine_id).unwrap_or_default(),
            engine_id: engine_id.to_string(),
        }
    }


    pub fn encode(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let m = Message::RemoveRequested {
            name: "vlc".into(),
            mode: RemoveMode::Complete,
        };
        let bytes = m.encode().unwrap();
        match Message::decode(&bytes).unwrap() {
            Message::RemoveRequested { name, mode } => {
                assert_eq!(name, "vlc");
                assert_eq!(mode, RemoveMode::Complete);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn unit_variant() {
        let bytes = Message::UiReady.encode().unwrap();
        assert!(matches!(Message::decode(&bytes).unwrap(), Message::UiReady));
    }

    #[test]
    fn flags() {
        for m in [
            RemoveMode::Basic,
            RemoveMode::Reset,
            RemoveMode::Clean,
            RemoveMode::Force,
            RemoveMode::Complete,
        ] {
            assert_eq!(RemoveMode::from_flag(m.flag()), Some(m));
        }
        assert_eq!(RemoveMode::from_flag("-Syu"), None);
    }

    #[test]
    fn package_update_fields_default_when_an_old_module_answers() {
        let old = r#"{"name":"vlc","repo":"extra","version":"3.0","description":"","installed":true}"#;
        let pkg: Package = serde_json::from_str(old).unwrap();
        assert!(pkg.installed_version.is_empty());
        assert!(!pkg.update_available);
    }

    #[test]
    fn installed_version_helper_ignores_missing_or_placeholder_versions() {
        let mut pkg = Package {
            version: "3.0.7-1".into(),
            ..Default::default()
        };
        pkg.set_installed_version("3.0.6-1", true);
        assert_eq!(pkg.installed_version, "3.0.6-1");
        assert!(pkg.update_available);

        // No local copy: never an update.
        pkg.set_installed_version("", true);
        assert!(!pkg.update_available);

        // A fallback row with no repository version cannot be compared.
        pkg.version = "unknown".into();
        pkg.set_installed_version("3.0.6-1", true);
        assert!(!pkg.update_available);
        pkg.version = String::new();
        pkg.set_installed_version("3.0.6-1", true);
        assert!(!pkg.update_available);
    }

    #[test]
    fn secondary_messages_roundtrip() {
        let msgs = vec![
            Message::SecondSearchRequested {
                manager: "flatpak".into(),
                query: "firefox".into(),
                generation: 42,
                remote: Some("flathub".into()),
                scope: Some(SecondPackageScope::User),
            },
            Message::SecondInstallRequested {
                manager: "flatpak".into(),
                request: SecondPackageTarget {
                    manager: "flatpak".into(),
                    native_id: "org.mozilla.firefox".into(),
                    ..Default::default()
                },
                options: SecondInstallOptions::default(),
            },
            Message::SecondOperationFinished {
                manager: "flatpak".into(),
                operation_id: 7,
                action: "install".into(),
                target: "org.mozilla.firefox".into(),
                success: false,
                exit_code: 1,
                error: Some(SecondManagerError::Cancelled),
            },
        ];
        for msg in msgs {
            let bytes = msg.encode().unwrap();
            let _decoded = Message::decode(&bytes).unwrap();
        }
    }
}
