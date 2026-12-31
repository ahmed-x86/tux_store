//! Secondary package managers (Flatpak, Snap, …).
//!
//! A secondary manager **augments** the system's primary package manager
//! instead of replacing it: a machine has exactly one primary engine
//! ([`crate::package_engine::PackageEngine`]: pacman, apt, dnf) and any number
//! of secondary managers at the same time. They are therefore a separate trait
//! with a separate registry
//! (`tux-prime-package-manager::second_package_manager_registry`) and never
//! appear in `PackageEngine::available_engines()`.
//!
//! Why not a bit on `Capabilities` or one more `PackageEngine`:
//! * no distro taxonomy (categories/groups/repositories come from remotes such
//!   as Flathub), no system upgrade/downgrade in the primary sense;
//! * package ids are not names in the distro repositories
//!   (`org.mozilla.firefox`, snap names) and can collide with them, so package
//!   ids carry a composite prefix `"<manager id>:<native id>"`
//!   (see [`second_package_id`] and [`second_runtime_id`]);
//! * elevation differs (Flatpak user installs need no root, Snap does);
//! * several can be enabled at once, each independently.

use crate::package_engine::{OperationHandle, TxEmitter};
use crate::Package;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Installation scope for secondary package managers (e.g. Flatpak `--user` vs `--system`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondPackageScope {
    #[default]
    User,
    System,
    Installation(String),
}

impl SecondPackageScope {
    pub fn label(&self) -> String {
        match self {
            Self::User => "User".into(),
            Self::System => "System".into(),
            Self::Installation(name) => name.clone(),
        }
    }

    pub fn key(&self) -> &str {
        match self {
            Self::User => "user",
            Self::System => "system",
            Self::Installation(name) => name.as_str(),
        }
    }
}

/// Kind of ref/package inside a secondary manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondPackageKind {
    #[default]
    App,
    Runtime,
    Addon,
}

/// Target descriptor for a secondary-manager query or transaction.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondPackageTarget {
    #[serde(default)]
    pub manager: String,
    #[serde(default)]
    pub native_id: String,
    /// AppStream component id kept distinct from `native_id` (section 3.5).
    #[serde(default)]
    pub component_id: Option<String>,
    #[serde(default)]
    pub kind: SecondPackageKind,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub scope: Option<SecondPackageScope>,
}

/// Options for installing an app, runtime, add-on, or local file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondInstallOptions {
    #[serde(default)]
    pub target: Option<SecondPackageTarget>,
    #[serde(default)]
    pub scope: Option<SecondPackageScope>,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub runtime: bool,
    #[serde(default)]
    pub local_file: Option<PathBuf>,
    #[serde(default)]
    pub confirm_remote: bool,
}

/// Options for uninstalling a secondary package.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondRemoveOptions {
    #[serde(default)]
    pub scope: Option<SecondPackageScope>,
    #[serde(default)]
    pub remove_unused: bool,
    #[serde(default)]
    pub delete_data: bool,
}

/// Screenshot reference from AppStream metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondScreenshotRef {
    pub url: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

/// Release note entry from AppStream metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondRelease {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
}

/// URL entry from AppStream metadata (`homepage`, `bugtracker`, `vcs-browser`, etc.).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondUrlRef {
    pub kind: String,
    pub url: String,
}

/// End-of-life and optional replacement marker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondEolInfo {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub rebase_to: Option<String>,
}

/// Available source for a package on a specific remote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondPackageSource {
    pub remote: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub download_size: Option<u64>,
    #[serde(default)]
    pub installed_size: Option<u64>,
    #[serde(default)]
    pub eol: Option<SecondEolInfo>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub verified_method: Option<String>,
}

/// Installed ref in a specific scope (a package may be installed in both User and System).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondInstalledEntry {
    pub scope: SecondPackageScope,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub commit: Option<String>,
    #[serde(default)]
    pub installed_size: u64,
    #[serde(default)]
    pub kind: SecondPackageKind,
    #[serde(default)]
    pub eol: Option<SecondEolInfo>,
}

/// Risk tier for sandbox permissions (based on isolation impact).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(PartialOrd, Ord)]
pub enum SecondPermissionRisk {
    High,
    Medium,
    #[default]
    Low,
}

/// Whether a permission capability is requested or absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondPermissionState {
    #[default]
    Granted,
    Absent,
}

/// Individual parsed metadata token and its human explanation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondPermissionDetail {
    pub raw_token: String,
    pub explanation: String,
    #[serde(default)]
    pub risk: SecondPermissionRisk,
    #[serde(default)]
    pub state: SecondPermissionState,
}

/// User-facing grouped permission row.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondPermissionRow {
    pub group_id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub risk: SecondPermissionRisk,
    #[serde(default)]
    pub state: SecondPermissionState,
    #[serde(default)]
    pub items: Vec<SecondPermissionDetail>,
    #[serde(default)]
    pub malformed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondPermissionDiffKind {
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondPermissionDiffItem {
    pub kind: SecondPermissionDiffKind,
    pub group_id: String,
    pub raw_token: String,
    pub explanation: String,
    #[serde(default)]
    pub risk: SecondPermissionRisk,
}

/// Available update entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondUpdate {
    pub target: SecondPackageTarget,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub old_version: String,
    #[serde(default)]
    pub new_version: String,
    #[serde(default)]
    pub old_commit: Option<String>,
    #[serde(default)]
    pub new_commit: Option<String>,
    #[serde(default)]
    pub eol: Option<SecondEolInfo>,
    #[serde(default)]
    pub permission_diff: Vec<SecondPermissionDiffItem>,
}

/// Configured remote repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondRemote {
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub scope: SecondPackageScope,
    #[serde(default = "default_true")]
    pub gpg_verify: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecondLocalFileKind {
    #[default]
    FlatpakRef,
    Bundle,
    FlatpakRepo,
}

/// Read-only preview of a `.flatpakref`, `.flatpak`, or `.flatpakrepo` file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondLocalFile {
    pub path: PathBuf,
    pub kind: SecondLocalFileKind,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub runtime_repo: Option<String>,
    #[serde(default)]
    pub is_runtime: bool,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub has_gpg_key: bool,
    #[serde(default)]
    pub validation_error: Option<String>,
}

/// Rich details for a secondary-manager app/runtime/addon.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondPackageDetails {
    pub target: SecondPackageTarget,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub developer: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub local_icon_paths: Vec<String>,
    #[serde(default)]
    pub screenshots: Vec<SecondScreenshotRef>,
    #[serde(default)]
    pub releases: Vec<SecondRelease>,
    #[serde(default)]
    pub urls: Vec<SecondUrlRef>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub verified_method: Option<String>,
    #[serde(default)]
    pub bundle_ref: Option<String>,
    #[serde(default)]
    pub remotes: Vec<SecondPackageSource>,
    #[serde(default)]
    pub installed_scopes: Vec<SecondInstalledEntry>,
    #[serde(default)]
    pub permissions: Vec<SecondPermissionRow>,
    #[serde(default)]
    pub permissions_malformed: usize,
    #[serde(default)]
    pub permission_diff: Vec<SecondPermissionDiffItem>,
    #[serde(default)]
    pub addons: Vec<Package>,
    #[serde(default)]
    pub eol: Option<SecondEolInfo>,
    #[serde(default)]
    pub available_update: Option<SecondUpdate>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub metadata_missing_catalog: bool,
}

/// Stable secondary-manager error classification (UI renders plain messages without parsing stderr).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecondManagerError {
    Unavailable,
    InvalidInput { detail: String },
    NotFound { detail: String },
    RemoteNotFound { remote: String },
    CatalogMissing,
    Cancelled,
    PermissionDenied { detail: String },
    Unsupported,
    CommandFailed { detail: String },
}

impl SecondManagerError {
    pub fn user_message(&self) -> String {
        match self {
            Self::Unavailable => {
                "Flatpak is not installed. Run Set up Flatpak or install the flatpak package, then try again.".into()
            }
            Self::InvalidInput { detail } => {
                if detail.is_empty() {
                    "Invalid Flatpak identifier or path.".into()
                } else {
                    format!("Invalid input: {detail}")
                }
            }
            Self::NotFound { detail } => {
                if detail.is_empty() {
                    "Application or ref not found.".into()
                } else {
                    format!("Not found: {detail}")
                }
            }
            Self::RemoteNotFound { remote } => {
                if remote.is_empty() {
                    "No Flatpak remotes are configured. Add a remote (such as Flathub) in Flatpak settings.".into()
                } else {
                    format!("Remote \"{remote}\" was not found in the selected installation scope.")
                }
            }
            Self::CatalogMissing => {
                "Flatpak AppStream catalog is missing or empty. Click Refresh catalogs to download metadata.".into()
            }
            Self::Cancelled => "Operation was cancelled.".into(),
            Self::PermissionDenied { detail } => {
                if detail.is_empty() {
                    "Authorization was cancelled or denied. The operation was not started and no changes were made.".into()
                } else {
                    format!("Authorization denied ({detail}). No changes were made.")
                }
            }
            Self::Unsupported => "This operation is not supported by this secondary package manager.".into(),
            Self::CommandFailed { detail } => {
                if detail.is_empty() {
                    "Flatpak command failed. Open the console to inspect the output.".into()
                } else {
                    format!("Flatpak command failed: {detail}")
                }
            }
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::InvalidInput { detail }
            | Self::NotFound { detail }
            | Self::PermissionDenied { detail }
            | Self::CommandFailed { detail } => (!detail.is_empty()).then_some(detail.as_str()),
            Self::RemoteNotFound { remote } => (!remote.is_empty()).then_some(remote.as_str()),
            _ => None,
        }
    }
}

/// What a secondary manager can do. Plain bools so it is trivially `Copy` and
/// comparable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondManagerCapabilities {
    #[serde(default)]
    pub search: bool,
    #[serde(default)]
    pub installed_list: bool,
    #[serde(default)]
    pub install: bool,
    #[serde(default)]
    pub remove: bool,
    #[serde(default)]
    pub updates: bool,
    #[serde(default)]
    pub details: bool,
    #[serde(default)]
    pub addons: bool,
    #[serde(default)]
    pub remotes: bool,
    #[serde(default)]
    pub upgrade: bool,
    #[serde(default)]
    pub local_install: bool,
    #[serde(default)]
    pub repair: bool,
    #[serde(default)]
    pub cleanup: bool,
    #[serde(default)]
    pub launch: bool,
    #[serde(default)]
    pub permissions: bool,
}

impl SecondManagerCapabilities {
    pub const NONE: Self = Self {
        search: false,
        installed_list: false,
        install: false,
        remove: false,
        updates: false,
        details: false,
        addons: false,
        remotes: false,
        upgrade: false,
        local_install: false,
        repair: false,
        cleanup: false,
        launch: false,
        permissions: false,
    };
}

/// One secondary manager as shown in Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondManagerInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    /// The tool is installed on this machine.
    pub available: bool,
    /// The manager implements queries/transactions (false for scaffolds).
    pub implemented: bool,
}

/// Composite package id for a secondary-manager application,
/// e.g. `flatpak:org.mozilla.firefox`.
pub fn second_package_id(manager_id: &str, native_id: &str) -> String {
    format!("{manager_id}:{native_id}")
}

/// Composite package id for a secondary-manager runtime or add-on,
/// e.g. `flatpak:runtime:org.gnome.Platform`.
pub fn second_runtime_id(manager_id: &str, native_id: &str) -> String {
    format!("{manager_id}:runtime:{native_id}")
}

/// Format the composite id for a [`SecondPackageTarget`].
pub fn second_target_composite_id(target: &SecondPackageTarget) -> String {
    match target.kind {
        SecondPackageKind::App => second_package_id(&target.manager, &target.native_id),
        SecondPackageKind::Runtime | SecondPackageKind::Addon => {
            second_runtime_id(&target.manager, &target.native_id)
        }
    }
}

/// Split a composite id back into `(manager id, native id)`.
pub fn split_second_package_id(id: &str) -> Option<(&str, &str)> {
    let (manager, native) = id.split_once(':')?;
    if manager.is_empty() || native.is_empty() {
        None
    } else {
        Some((manager, native))
    }
}

/// Split a composite id into `(manager id, kind, native id)`, recognizing the
/// `runtime:` namespace used to keep runtimes/add-ons distinct from applications.
pub fn split_second_composite_id(id: &str) -> Option<(&str, SecondPackageKind, &str)> {
    let (manager, rest) = split_second_package_id(id)?;
    if let Some(native) = rest.strip_prefix("runtime:") {
        if native.is_empty() {
            None
        } else {
            Some((manager, SecondPackageKind::Runtime, native))
        }
    } else {
        Some((manager, SecondPackageKind::App, rest))
    }
}

/// A package manager that adds software sources next to the primary one.
pub trait SecondPackageManager: Send + Sync {
    /// Stable id (`"flatpak"`, `"snap"`), also the prefix of composite package
    /// ids.
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// Is the tool installed on this machine? Must not spawn subprocesses during startup.
    fn is_available_on_this_system(&self) -> bool;
    /// Lazily probe whether the tool is usable (e.g. `flatpak --version`).
    fn probe_status(&self, _refresh: bool) -> (bool, Option<SecondManagerError>) {
        let ok = self.is_available_on_this_system();
        (ok, (!ok).then_some(SecondManagerError::Unavailable))
    }
    fn capabilities(&self) -> SecondManagerCapabilities {
        SecondManagerCapabilities::NONE
    }

    fn search(&self, _query: &str) -> Vec<Package> {
        Vec::new()
    }
    fn search_with_options(
        &self,
        query: &str,
        _remote: Option<&str>,
        _scope: Option<&SecondPackageScope>,
    ) -> Result<Vec<Package>, SecondManagerError> {
        Ok(self.search(query))
    }
    fn discover_packages(
        &self,
        _category: Option<&str>,
        _remote: Option<&str>,
    ) -> Result<(Vec<Package>, Vec<(String, usize)>), SecondManagerError> {
        Err(SecondManagerError::Unsupported)
    }
    fn installed_list(&self) -> Vec<Package> {
        Vec::new()
    }
    fn installed_with_options(
        &self,
        _include_runtimes: bool,
    ) -> Result<Vec<Package>, SecondManagerError> {
        Ok(self.installed_list())
    }
    fn details(&self, _target: &SecondPackageTarget) -> Option<SecondPackageDetails> {
        None
    }
    fn addons(&self, _target: &SecondPackageTarget) -> Vec<Package> {
        Vec::new()
    }
    fn updates(&self) -> Result<Vec<SecondUpdate>, SecondManagerError> {
        Ok(Vec::new())
    }
    fn remotes(&self) -> Result<Vec<SecondRemote>, SecondManagerError> {
        Ok(Vec::new())
    }
    fn preview_local_file(&self, path: &Path) -> SecondLocalFile {
        SecondLocalFile {
            path: path.to_path_buf(),
            validation_error: Some(SecondManagerError::Unsupported.user_message()),
            ..Default::default()
        }
    }
    fn list_unused(
        &self,
        _scope: &SecondPackageScope,
    ) -> Result<Vec<SecondPackageTarget>, SecondManagerError> {
        Ok(Vec::new())
    }
    fn resolve_icon_paths(&self, _native_id: &str) -> (Vec<String>, Option<String>) {
        (Vec::new(), None)
    }

    fn install(&self, _native_id: &str, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support installs yet.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn remove(&self, _native_id: &str, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support removals yet.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }

    fn install_with(
        &self,
        request: &SecondPackageTarget,
        _options: &SecondInstallOptions,
        emit: TxEmitter,
    ) -> OperationHandle {
        self.install(&request.native_id, emit)
    }
    fn remove_with(
        &self,
        target: &SecondPackageTarget,
        _options: &SecondRemoveOptions,
        emit: TxEmitter,
    ) -> OperationHandle {
        self.remove(&target.native_id, emit)
    }
    fn update(&self, _target: &SecondPackageTarget, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support single-package updates.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn upgrade_all(&self, _scope: Option<&SecondPackageScope>, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support upgrades.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn refresh_catalogs(
        &self,
        _scope: Option<&SecondPackageScope>,
        emit: TxEmitter,
    ) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support catalog refresh.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn add_remote(
        &self,
        _name: &str,
        _url: &str,
        _scope: &SecondPackageScope,
        _gpg_verify: bool,
        emit: TxEmitter,
    ) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support adding remotes.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn remove_remote(
        &self,
        _name: &str,
        _scope: &SecondPackageScope,
        _force: bool,
        emit: TxEmitter,
    ) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support removing remotes.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn modify_remote_url(
        &self,
        _name: &str,
        _new_url: &str,
        _scope: &SecondPackageScope,
        emit: TxEmitter,
    ) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support modifying remotes.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    /// Change a remote's name, URL and/or GPG verification. Empty values keep
    /// the current settings; `gpg_verify: None` keeps the current value.
    fn modify_remote(
        &self,
        name: &str,
        new_name: &str,
        new_url: &str,
        scope: &SecondPackageScope,
        _gpg_verify: Option<bool>,
        emit: TxEmitter,
    ) -> OperationHandle {
        if new_name.trim().is_empty() || new_name.trim() == name {
            return self.modify_remote_url(name, new_url, scope, emit);
        }
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support renaming remotes.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn local_install(
        &self,
        _path: &Path,
        _options: &SecondInstallOptions,
        emit: TxEmitter,
    ) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support local file installs.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn repair(&self, _scope: &SecondPackageScope, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support repair.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn cleanup_unused(&self, _scope: &SecondPackageScope, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support cleanup.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn launch(&self, _target: &SecondPackageTarget) -> Result<(), SecondManagerError> {
        Err(SecondManagerError::Unsupported)
    }
    fn kill(&self, _target: &SecondPackageTarget) -> Result<(), SecondManagerError> {
        Err(SecondManagerError::Unsupported)
    }
    fn invalidate_caches(&self) {}
    fn shed_caches(&self) {}

    /// Summary for Settings.
    fn info(&self) -> SecondManagerInfo {
        SecondManagerInfo {
            id: self.id().into(),
            label: self.display_name().into(),
            description: self.description().into(),
            available: self.is_available_on_this_system(),
            implemented: self.capabilities() != SecondManagerCapabilities::NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_ids_roundtrip() {
        let id = second_package_id("flatpak", "org.mozilla.firefox");
        assert_eq!(id, "flatpak:org.mozilla.firefox");
        assert_eq!(
            split_second_package_id(&id),
            Some(("flatpak", "org.mozilla.firefox"))
        );
        assert_eq!(
            split_second_composite_id(&id),
            Some(("flatpak", SecondPackageKind::App, "org.mozilla.firefox"))
        );
        let rt = second_runtime_id("flatpak", "org.gnome.Platform");
        assert_eq!(rt, "flatpak:runtime:org.gnome.Platform");
        assert_eq!(
            split_second_composite_id(&rt),
            Some(("flatpak", SecondPackageKind::Runtime, "org.gnome.Platform"))
        );
        assert_eq!(split_second_package_id("firefox"), None);
        assert_eq!(split_second_package_id(":x"), None);
        assert_eq!(split_second_composite_id("flatpak:runtime:"), None);
    }

    #[test]
    fn error_messages_are_non_empty() {
        for err in [
            SecondManagerError::Unavailable,
            SecondManagerError::InvalidInput {
                detail: "bad".into(),
            },
            SecondManagerError::NotFound {
                detail: "org.x.Y".into(),
            },
            SecondManagerError::RemoteNotFound {
                remote: "flathub".into(),
            },
            SecondManagerError::CatalogMissing,
            SecondManagerError::Cancelled,
            SecondManagerError::PermissionDenied {
                detail: "polkit".into(),
            },
            SecondManagerError::Unsupported,
            SecondManagerError::CommandFailed {
                detail: "exit 1".into(),
            },
        ] {
            assert!(!err.user_message().is_empty());
        }
    }
}
