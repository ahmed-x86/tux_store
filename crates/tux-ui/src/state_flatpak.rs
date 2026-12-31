//! Flatpak page and Flatpak settings state (secondary package manager).

use crate::config::{self, FlatpakScopeConfig};
use crate::convert;
use crate::{
    AppView, MainWindow, UiFlatpakDetails, UiFlatpakPermission, UiFlatpakRemote, UiFlatpakUpdate,
    UiPackage,
};
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;
use tux_abi::second_package_manager::*;
use tux_abi::{Message, Package};

pub struct FlatpakUi {
    pub available: bool,
    pub implemented: bool,
    pub enabled: bool,
    pub default_scope: String,
    pub status: String,
    pub tab: i32,
    pub query: String,
    pub generation: u64,
    pub search_generation: u64,
    pub discover_all: Vec<Package>,
    pub installed_all: Vec<Package>,
    pub updates_all: Vec<SecondUpdate>,
    pub remotes: Vec<SecondRemote>,
    pub details: Option<SecondPackageDetails>,
    pub details_target: Option<SecondPackageTarget>,
    pub details_error: String,
    pub busy: bool,
    pub discover_model: Rc<VecModel<UiPackage>>,
    pub installed_model: Rc<VecModel<UiPackage>>,
    pub updates_model: Rc<VecModel<UiFlatpakUpdate>>,
    pub remotes_model: Rc<VecModel<UiFlatpakRemote>>,
}

impl FlatpakUi {
    pub fn new() -> Self {
        let cfg = config::load();
        Self {
            available: false,
            implemented: true,
            enabled: cfg.flatpak.enabled,
            default_scope: cfg.flatpak.default_scope.as_str().into(),
            status: "Flatpak".into(),
            tab: 0,
            query: String::new(),
            generation: 0,
            search_generation: 0,
            discover_all: Vec::new(),
            installed_all: Vec::new(),
            updates_all: Vec::new(),
            remotes: Vec::new(),
            details: None,
            details_target: None,
            details_error: String::new(),
            busy: false,
            discover_model: Rc::new(VecModel::default()),
            installed_model: Rc::new(VecModel::default()),
            updates_model: Rc::new(VecModel::default()),
            remotes_model: Rc::new(VecModel::default()),
        }
    }
}

fn risk_label(r: SecondPermissionRisk) -> &'static str {
    match r {
        SecondPermissionRisk::High => "High",
        SecondPermissionRisk::Medium => "Medium",
        SecondPermissionRisk::Low => "Low",
    }
}

fn to_ui_details(d: &SecondPackageDetails, update: Option<&SecondUpdate>) -> UiFlatpakDetails {
    let perms: Vec<UiFlatpakPermission> = d
        .permissions
        .iter()
        .map(|row| {
            let items: Vec<SharedString> = row
                .items
                .iter()
                .map(|it| SharedString::from(format!("{} — {}", it.raw_token, it.explanation)))
                .collect();
            UiFlatpakPermission {
                title: row.title.as_str().into(),
                summary: row.summary.as_str().into(),
                risk: risk_label(row.risk).into(),
                absent: row.state == SecondPermissionState::Absent,
                items: ModelRc::new(VecModel::from(items)),
            }
        })
        .collect();
    let installed_user = d
        .installed_scopes
        .iter()
        .any(|e| e.scope == SecondPackageScope::User);
    let installed_system = d
        .installed_scopes
        .iter()
        .any(|e| e.scope == SecondPackageScope::System);
    let installed_version = d
        .installed_scopes
        .first()
        .map(|e| {
            if e.version.is_empty() {
                e.branch.clone()
            } else {
                e.version.clone()
            }
        })
        .unwrap_or_default();
    let new_version = update
        .map(|u| u.new_version.clone())
        .or_else(|| d.available_update.as_ref().map(|u| u.new_version.clone()))
        .unwrap_or_default();
    let remotes = d
        .remotes
        .iter()
        .map(|r| {
            if r.branch.is_some() {
                format!("{} ({})", r.remote, r.branch.clone().unwrap_or_default())
            } else {
                r.remote.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let eol = d.eol.as_ref().map(|e| e.message.clone()).unwrap_or_default();
    let replacement = d
        .eol
        .as_ref()
        .and_then(|e| e.rebase_to.clone())
        .unwrap_or_default();
    UiFlatpakDetails {
        loaded: true,
        native_id: d.target.native_id.as_str().into(),
        name: if d.name.is_empty() {
            d.target.native_id.as_str().into()
        } else {
            d.name.as_str().into()
        },
        summary: d.summary.as_str().into(),
        description: d.description.as_str().into(),
        developer: d.developer.as_str().into(),
        categories: d.categories.join(", ").into(),
        verified: d.verified,
        eol: eol.into(),
        replacement: replacement.into(),
        permissions: ModelRc::new(VecModel::from(perms)),
        malformed: d.permissions_malformed as i32,
        installed_user,
        installed_system,
        update_available: update.is_some() || d.available_update.is_some(),
        installed_version: installed_version.into(),
        new_version: new_version.into(),
        remotes: remotes.into(),
        error: String::new().into(),
    }
}

fn target_from_package(p: &Package) -> Option<SecondPackageTarget> {
    let rest = p.name.strip_prefix("flatpak:")?;
    let (kind, native) = match rest.strip_prefix("runtime:") {
        Some(n) => (SecondPackageKind::Runtime, n),
        None => (SecondPackageKind::App, rest),
    };
    let origin = p
        .repo
        .strip_prefix("flatpak:")
        .map(|s| s.split_whitespace().next().unwrap_or("").to_string())
        .filter(|s| !s.is_empty());
    let scope = if p.repo.contains("(System)") {
        Some(SecondPackageScope::System)
    } else if p.repo.contains("(User)") {
        Some(SecondPackageScope::User)
    } else {
        None
    };
    Some(SecondPackageTarget {
        manager: "flatpak".into(),
        native_id: native.into(),
        kind,
        origin,
        scope,
        ..Default::default()
    })
}

fn scope_from_int(v: i32) -> SecondPackageScope {
    if v == 1 {
        SecondPackageScope::System
    } else {
        SecondPackageScope::User
    }
}

impl crate::state::State {
    pub fn flatpak_bind(&self, ui: &MainWindow) {
        let fp = &self.flatpak;
        ui.set_flatpak_discover(ModelRc::from(fp.discover_model.clone()));
        ui.set_flatpak_installed(ModelRc::from(fp.installed_model.clone()));
        ui.set_flatpak_updates(ModelRc::from(fp.updates_model.clone()));
        ui.set_flatpak_remotes(ModelRc::from(fp.remotes_model.clone()));
        ui.set_flatpak_enabled(fp.enabled);
        ui.set_flatpak_default_scope(fp.default_scope.as_str().into());
        ui.set_flatpak_status(fp.status.as_str().into());
        ui.set_flatpak_details(UiFlatpakDetails::default());
    }

    /// Called once at startup: only reads config, never spawns flatpak.
    pub fn flatpak_startup(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_flatpak_enabled(self.flatpak.enabled);
            ui.set_flatpak_default_scope(self.flatpak.default_scope.as_str().into());
        }
    }

    fn refresh_flatpak_globals(&self) {
        if let Some(ui) = self.ui.upgrade() {
            let fp = &self.flatpak;
            ui.set_flatpak_available(fp.available);
            ui.set_flatpak_implemented(fp.implemented);
            ui.set_flatpak_enabled(fp.enabled);
            ui.set_flatpak_default_scope(fp.default_scope.as_str().into());
            ui.set_flatpak_status(fp.status.as_str().into());
            ui.set_flatpak_tab(fp.tab);
            ui.set_flatpak_loading(false);
            ui.set_flatpak_error(fp.details_error.as_str().into());
            ui.set_flatpak_busy(fp.busy);
        }
    }

    fn request_flatpak_status(&self) {
        self.bus.publish(&Message::SecondStatusRequested {
            manager: "flatpak".into(),
            refresh: false,
        });
        self.bus.publish(&Message::SecondRemotesRequested {
            manager: "flatpak".into(),
        });
    }

    /// Opening Settings > Second package managers > Flatpak: probe status
    /// and list remotes so the page shows whether Flatpak is installed.
    pub fn open_flatpak_settings(&mut self) {
        self.flatpak.enabled = config::load().flatpak.enabled;
        self.request_flatpak_status();
        self.refresh_flatpak_globals();
    }

    pub fn open_flatpak_page(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Flatpak);
            ui.set_menu_open(false);
        }
        self.flatpak.tab = 0;
        self.flatpak.details = None;
        self.flatpak.details_target = None;
        self.flatpak.details_error.clear();
        self.flatpak.query.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_flatpak_details(UiFlatpakDetails::default());
            ui.set_flatpak_query("".into());
        }
        self.request_flatpak_status();
        self.request_flatpak_discover();
        self.request_flatpak_installed();
        self.request_flatpak_updates();
    }

    fn request_flatpak_discover(&mut self) {
        self.flatpak.generation += 1;
        let q = self.flatpak.query.trim().to_string();
        if q.is_empty() {
            self.bus.publish(&Message::SecondDiscoverRequested {
                manager: "flatpak".into(),
                generation: self.flatpak.generation,
                category: None,
                remote: None,
            });
        } else {
            self.bus.publish(&Message::SecondSearchRequested {
                manager: "flatpak".into(),
                query: q,
                generation: self.flatpak.generation,
                remote: None,
                scope: None,
            });
        }
        self.refresh_flatpak_globals();
    }

    fn request_flatpak_installed(&self) {
        self.bus.publish(&Message::SecondInstalledRequested {
            manager: "flatpak".into(),
            generation: self.flatpak.generation,
            include_runtimes: false,
        });
    }

    fn request_flatpak_updates(&self) {
        self.bus.publish(&Message::SecondUpdatesRequested {
            manager: "flatpak".into(),
            generation: self.flatpak.generation,
        });
    }

    pub(crate) fn request_flatpak_details(&mut self, target: SecondPackageTarget) {
        self.flatpak.generation += 1;
        self.flatpak.details = None;
        self.flatpak.details_target = Some(target.clone());
        self.flatpak.details_error.clear();
        self.bus.publish(&Message::SecondDetailsRequested {
            manager: "flatpak".into(),
            target,
            generation: self.flatpak.generation,
        });
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Flatpak);
            ui.set_menu_open(false);
        }
        self.request_flatpak_status();
    }

    pub fn flatpak_back(&mut self) {
        if self.flatpak.details.is_some() {
            self.flatpak.details = None;
            self.flatpak.details_target = None;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_flatpak_details(UiFlatpakDetails::default());
            }
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_view(AppView::Main);
        }
    }

    pub fn flatpak_details_back(&mut self) {
        self.flatpak_back();
    }

    pub fn open_console(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_show_console(true);
        }
    }

    pub fn flatpak_tab_changed(&mut self, tab: i32) {
        self.flatpak.tab = tab;
        match tab {
            1 => self.request_flatpak_installed(),
            2 => self.request_flatpak_updates(),
            _ => self.request_flatpak_discover(),
        }
        self.refresh_flatpak_globals();
    }

    pub fn flatpak_query_edited(&mut self, q: &str) {
        self.flatpak.query = q.to_string();
        self.request_flatpak_discover();
    }

    pub fn flatpak_app_clicked(&mut self, pkg: UiPackage) {
        let p = convert::from_ui(&pkg);
        if let Some(target) = target_from_package(&p) {
            self.request_flatpak_details(target);
        }
    }

    /// Intercept the shared `app_clicked` callback for Flatpak rows.
    pub fn open_flatpak_if_flatpak(&mut self, pkg: &Package) -> bool {
        if !pkg.name.starts_with("flatpak:") {
            return false;
        }
        if let Some(target) = target_from_package(pkg) {
            self.request_flatpak_details(target);
            return true;
        }
        false
    }

    pub fn flatpak_install(&mut self, scope: i32) {
        if self.flatpak.details_target.is_none() {
            if let Some(cur) = self.current.as_ref().and_then(|p| target_from_package(p)) {
                self.flatpak.details_target = Some(cur);
            }
        }
        let Some(mut target) = self.flatpak.details_target.clone() else {
            return;
        };
        let scope = scope_from_int(scope);
        target.scope = Some(scope.clone());
        let options = SecondInstallOptions {
            target: Some(target.clone()),
            scope: Some(scope),
            remote: target.origin.clone(),
            ..Default::default()
        };
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondInstallRequested {
            manager: "flatpak".into(),
            request: target,
            options,
        });
    }

    pub fn flatpak_remove(&mut self) {
        if self.flatpak.details_target.is_none() {
            if let Some(cur) = self.current.as_ref().and_then(|p| target_from_package(p)) {
                self.flatpak.details_target = Some(cur);
            }
        }
        let Some(mut target) = self.flatpak.details_target.clone() else {
            return;
        };
        let scope = self
            .flatpak
            .details
            .as_ref()
            .and_then(|d| {
                if d.installed_scopes.iter().any(|e| e.scope == SecondPackageScope::User) {
                    Some(SecondPackageScope::User)
                } else if d.installed_scopes.iter().any(|e| e.scope == SecondPackageScope::System) {
                    Some(SecondPackageScope::System)
                } else {
                    None
                }
            })
            .or_else(|| target.scope.clone())
            .unwrap_or_else(|| {
                if self.flatpak.default_scope == "system" {
                    SecondPackageScope::System
                } else {
                    SecondPackageScope::User
                }
            });
        target.scope = Some(scope.clone());
        let options = SecondRemoveOptions {
            scope: Some(scope),
            remove_unused: false,
            delete_data: false,
        };
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondRemoveRequested {
            manager: "flatpak".into(),
            target,
            options,
        });
    }

    pub fn flatpak_update(&mut self) {
        if self.flatpak.details_target.is_none() {
            if let Some(cur) = self.current.as_ref().and_then(|p| target_from_package(p)) {
                self.flatpak.details_target = Some(cur);
            }
        }
        let Some(mut target) = self.flatpak.details_target.clone() else {
            return;
        };
        if target.scope.is_none() {
            target.scope = self
                .flatpak
                .details
                .as_ref()
                .and_then(|d| d.installed_scopes.first().map(|e| e.scope.clone()));
        }
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondUpdateRequested {
            manager: "flatpak".into(),
            target,
        });
    }

    pub fn flatpak_upgrade_all(&mut self) {
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondUpgradeRequested {
            manager: "flatpak".into(),
            scope: None,
        });
    }

    pub fn flatpak_remote_modify(
        &mut self,
        name: &str,
        scope: &str,
        new_name: &str,
        new_url: &str,
        gpg_verify: bool,
    ) {
        let scope = if scope.eq_ignore_ascii_case("system") {
            SecondPackageScope::System
        } else {
            SecondPackageScope::User
        };
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondRemoteModifyRequested {
            manager: "flatpak".into(),
            name: name.to_string(),
            new_name: new_name.to_string(),
            new_url: new_url.to_string(),
            gpg_verify: Some(gpg_verify),
            scope,
        });
    }

    pub fn flatpak_refresh(&mut self, scope: i32) {
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondRefreshCatalogsRequested {
            manager: "flatpak".into(),
            scope: Some(scope_from_int(scope)),
        });
    }

    pub fn flatpak_repair(&mut self) {
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondRepairRequested {
            manager: "flatpak".into(),
            scope: self.default_flatpak_scope(),
        });
    }

    pub fn flatpak_cleanup(&mut self) {
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondCleanupRequested {
            manager: "flatpak".into(),
            scope: self.default_flatpak_scope(),
        });
    }

    fn default_flatpak_scope(&self) -> SecondPackageScope {
        if self.flatpak.default_scope == "system" {
            SecondPackageScope::System
        } else {
            SecondPackageScope::User
        }
    }

    pub fn flatpak_run(&mut self) {
        let Some(target) = self.flatpak.details_target.clone() else {
            return;
        };
        self.bus.publish(&Message::SecondRunRequested {
            manager: "flatpak".into(),
            target,
        });
    }

    pub fn flatpak_kill(&mut self) {
        let Some(target) = self.flatpak.details_target.clone() else {
            return;
        };
        self.bus.publish(&Message::SecondKillRequested {
            manager: "flatpak".into(),
            target,
        });
    }

    pub fn flatpak_enabled_toggled(&mut self, enabled: bool) {
        self.flatpak.enabled = enabled;
        let mut cfg = config::load();
        cfg.flatpak.enabled = enabled;
        config::save(&cfg);
        self.refresh_flatpak_globals();
    }

    pub fn flatpak_scope_changed(&mut self, scope: i32) {
        let scope = if scope == 1 {
            FlatpakScopeConfig::System
        } else {
            FlatpakScopeConfig::User
        };
        self.flatpak.default_scope = scope.as_str().into();
        let mut cfg = config::load();
        cfg.flatpak.default_scope = scope;
        config::save(&cfg);
        self.refresh_flatpak_globals();
    }

    pub fn flatpak_remote_remove(&mut self, name: &str, scope: &str) {
        let scope = if scope == "system" {
            SecondPackageScope::System
        } else {
            SecondPackageScope::User
        };
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondRemoteRemoveRequested {
            manager: "flatpak".into(),
            name: name.into(),
            scope,
            force: false,
        });
    }

    pub fn flatpak_remote_add(&mut self, name: &str, url: &str, scope: &str, gpg_verify: bool) {
        let scope = if scope == "system" {
            SecondPackageScope::System
        } else {
            SecondPackageScope::User
        };
        self.flatpak.busy = true;
        self.refresh_flatpak_globals();
        self.bus.publish(&Message::SecondRemoteAddRequested {
            manager: "flatpak".into(),
            name: name.into(),
            url: url.into(),
            scope,
            gpg_verify,
        });
    }

    fn rebuild_flatpak_discover(&mut self) {
        let rows: Vec<UiPackage> = self
            .flatpak
            .discover_all
            .iter()
            .map(|p| {
                let icon = self.icons.get(&p.name);
                convert::to_ui(p, icon)
            })
            .collect();
        self.flatpak.discover_model.set_vec(rows);
    }

    fn rebuild_flatpak_installed(&mut self) {
        let rows: Vec<UiPackage> = self
            .flatpak
            .installed_all
            .iter()
            .map(|p| {
                let icon = self.icons.get(&p.name);
                convert::to_ui(p, icon)
            })
            .collect();
        self.flatpak.installed_model.set_vec(rows);
    }

    fn rebuild_flatpak_updates(&mut self) {
        let rows: Vec<UiFlatpakUpdate> = self
            .flatpak
            .updates_all
            .iter()
            .map(|u| {
                let eol = u
                    .eol
                    .as_ref()
                    .map(|e| e.message.clone())
                    .unwrap_or_default();
                UiFlatpakUpdate {
                    name: u.target.native_id.as_str().into(),
                    pretty_name: if u.name.is_empty() {
                        u.target.native_id.as_str().into()
                    } else {
                        u.name.as_str().into()
                    },
                    old_version: u.old_version.as_str().into(),
                    new_version: u.new_version.as_str().into(),
                    scope: u
                        .target
                        .scope
                        .as_ref()
                        .map(|s| s.label())
                        .unwrap_or_default()
                        .into(),
                    eol: eol.into(),
                }
            })
            .collect();
        self.flatpak.updates_model.set_vec(rows);
    }

    fn rebuild_flatpak_remotes(&mut self) {
        let rows: Vec<UiFlatpakRemote> = self
            .flatpak
            .remotes
            .iter()
            .map(|r| UiFlatpakRemote {
                name: r.name.as_str().into(),
                url: r.url.as_str().into(),
                scope: r.scope.label().into(),
                gpg_verify: r.gpg_verify,
                disabled: r.disabled,
            })
            .collect();
        self.flatpak.remotes_model.set_vec(rows);
    }

    fn on_flatpak_finished(&mut self, success: bool, error: Option<SecondManagerError>) {
        self.flatpak.busy = false;
        if let Some(err) = &error {
            self.push_notice(err.user_message());
        }
        if success {
            self.flatpak.details_error.clear();
        }
        self.request_flatpak_status();
        self.request_flatpak_discover();
        self.request_flatpak_installed();
        self.request_flatpak_updates();
        if let Some(target) = self.flatpak.details_target.clone() {
            self.request_flatpak_details(target);
        }
        self.refresh_flatpak_globals();
    }

    pub fn handle_second(&mut self, msg: Message) {
        match msg {
            Message::SecondStatusReady {
                manager,
                available,
                implemented,
                error,
                ..
            } if manager == "flatpak" => {
                self.flatpak.available = available;
                self.flatpak.implemented = implemented;
                self.flatpak.status = if available {
                    "Flatpak is installed and ready".into()
                } else {
                    match &error {
                        Some(e) => e.user_message(),
                        None => "Flatpak is not installed".into(),
                    }
                };
                self.refresh_flatpak_globals();
            }
            Message::SecondDiscoverReady {
                manager,
                generation,
                packages,
                error,
                ..
            } if manager == "flatpak" => {
                if generation == self.flatpak.generation {
                    self.flatpak.discover_all = packages;
                    self.flatpak.details_error = error.map(|e| e.user_message()).unwrap_or_default();
                    self.rebuild_flatpak_discover();
                    self.refresh_flatpak_globals();
                }
            }
            Message::SecondSearchReady {
                manager,
                query,
                generation,
                packages,
                error,
            } if manager == "flatpak" => {
                if generation == self.flatpak.search_generation {
                    self.search_flatpak = if error.is_some() { Vec::new() } else { packages.clone() };
                    self.apply_search_results();
                }
                if generation == self.flatpak.generation && query == self.flatpak.query {
                    self.flatpak.discover_all = packages;
                    self.flatpak.details_error = error.map(|e| e.user_message()).unwrap_or_default();
                    self.rebuild_flatpak_discover();
                    self.refresh_flatpak_globals();
                }
            }
            Message::SecondInstalledReady {
                manager,
                packages,
                error,
                ..
            } if manager == "flatpak" => {
                self.flatpak.installed_all = packages;
                if let Some(e) = error {
                    log::warn!("flatpak installed: {}", e.user_message());
                }
                self.rebuild_flatpak_installed();
                self.refresh_flatpak_globals();
            }
            Message::SecondUpdatesReady {
                manager,
                updates,
                error,
                ..
            } if manager == "flatpak" => {
                self.flatpak.updates_all = updates;
                if let Some(e) = error {
                    log::warn!("flatpak updates: {}", e.user_message());
                }
                self.rebuild_flatpak_updates();
                self.refresh_flatpak_globals();
            }
            Message::SecondRemotesReady {
                manager,
                remotes,
                error,
            } if manager == "flatpak" => {
                self.flatpak.remotes = remotes;
                if let Some(e) = error {
                    log::warn!("flatpak remotes: {}", e.user_message());
                }
                self.rebuild_flatpak_remotes();
                self.refresh_flatpak_globals();
            }
            Message::SecondDetailsReady {
                manager,
                target,
                generation,
                details,
                error,
            } if manager == "flatpak" => {
                if generation != self.flatpak.generation {
                    return;
                }
                if self.flatpak.details_target.as_ref() != Some(&target) {
                    return;
                }
                match details {
                    Some(d) => {
                        let update = self
                            .flatpak
                            .updates_all
                            .iter()
                            .find(|u| u.target.native_id == d.target.native_id)
                            .cloned();
                        let ui_details = to_ui_details(&d, update.as_ref());
                        let id = match d.target.kind {
                            SecondPackageKind::Runtime | SecondPackageKind::Addon => {
                                format!("flatpak:runtime:{}", d.target.native_id)
                            }
                            _ => format!("flatpak:{}", d.target.native_id),
                        };
                        let source = d
                            .remotes
                            .first()
                            .map(|r| {
                                let scope = d
                                    .installed_scopes
                                    .first()
                                    .map(|s| s.scope.label().to_string())
                                    .unwrap_or_default();
                                if scope.is_empty() {
                                    format!("flatpak:{}", r.remote)
                                } else {
                                    format!("flatpak:{} ({})", r.remote, scope)
                                }
                            })
                            .unwrap_or_else(|| "flatpak".into());
                        let installed = !d.installed_scopes.is_empty();
                        let mut pkg = Package {
                            name: id,
                            title: if d.name.is_empty() {
                                d.target.native_id.clone()
                            } else {
                                d.name.clone()
                            },
                            repo: source,
                            version: ui_details.new_version.to_string(),
                            description: if d.summary.is_empty() {
                                d.description.clone()
                            } else {
                                d.summary.clone()
                            },
                            installed,
                            installed_version: ui_details.installed_version.to_string(),
                            update_available: ui_details.update_available,
                        };
                        if pkg.version.is_empty() {
                            pkg.version = pkg.installed_version.clone();
                        }
                        self.flatpak.details = Some(d);
                        self.flatpak.details_error.clear();
                        if let Some(ui) = self.ui.upgrade() {
                            ui.set_flatpak_details(ui_details);
                            ui.set_flatpak_error("".into());
                            // Reuse the shared package page for Flatpak too.
                            ui.set_current_package(convert::to_ui(&pkg, None));
                            ui.set_current_details(crate::UiPackageDetails {
                                is_loading: false,
                                plan_ok: false,
                                ..Default::default()
                            });
                            ui.set_current_special_case(Default::default());
                            ui.set_current_is_flatpak(true);
                            ui.set_current_install(Default::default());
                            ui.set_view(AppView::Details);
                        }
                    }
                    None => {
                        self.flatpak.details = None;
                        self.flatpak.details_error = error
                            .map(|e| e.user_message())
                            .unwrap_or_else(|| "Application not found.".into());
                        if let Some(ui) = self.ui.upgrade() {
                            ui.set_flatpak_details(UiFlatpakDetails {
                                loaded: true,
                                error: self.flatpak.details_error.as_str().into(),
                                ..Default::default()
                            });
                            ui.set_flatpak_error(self.flatpak.details_error.as_str().into());
                        }
                    }
                }
                self.refresh_flatpak_globals();
            }
            Message::SecondOperationStarted {
                manager,
                operation_id,
                action,
                ..
            } if manager == "flatpak" => {
                log::info!("flatpak operation {operation_id}: {action}");
                self.flatpak.busy = true;
                self.console.clear();
                self.console_dirty = true;
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_show_console(true);
                }
                self.refresh_flatpak_globals();
            }
            Message::SecondOperationOutput {
                manager, text, ..
            } if manager == "flatpak" => {
                self.push_notice(text.trim().to_string());
                self.console.push(&text);
                self.console_dirty = true;
            }
            Message::SecondOperationFinished {
                manager,
                success,
                error,
                ..
            } if manager == "flatpak" => {
                self.on_flatpak_finished(success, error);
            }
            Message::SecondLaunchFinished {
                manager,
                action,
                success,
                error,
                ..
            } if manager == "flatpak" => {
                if !success {
                    if let Some(e) = error {
                        self.push_notice(e.user_message());
                    }
                }
                log::info!("flatpak {action}: success={success}");
            }
            _ => {}
        }
    }
}
