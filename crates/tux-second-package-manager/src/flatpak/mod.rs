//! Flatpak — native pure-Rust secondary package manager adapter.
//!
//! Uses only the `flatpak` CLI (for probing and all mutations) and read-only
//! AppStream/metadata files; never links `libflatpak` or OSTree.

mod catalog;
mod cli;
mod eol;
mod error;
mod installed;
mod metadata;
mod permissions;
mod remotes;

use catalog::{invalidate_catalog_cache, load_catalogs, CatalogEntry, CatalogSnapshot, InstallationRoots};
use cli::{
    run_query, spawn_transaction, validate_arch, validate_branch, validate_id,
    validate_local_file, validate_ref_or_id, validate_remote_name, FlatpakEnv, QUERY_TIMEOUT,
};
use error::classify_cli_failure;
use installed::{
    load_installed_metadata_with_fallback, load_remote_metadata_cached, query_installed,
    query_updates, InstalledRecord,
};
use permissions::{build_permissions, diff_permissions};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tux_abi::package_engine::{emit_output, emit_progress, OperationHandle, TxEmitter};
use tux_abi::paths::in_path;
use tux_abi::second_package_manager::{
    second_package_id, second_runtime_id, SecondInstallOptions, SecondLocalFile,
    SecondManagerCapabilities, SecondManagerError, SecondPackageDetails, SecondPackageKind,
    SecondPackageManager, SecondPackageScope, SecondPackageSource, SecondPackageTarget,
    SecondRemote, SecondRemoveOptions, SecondUpdate,
};
use tux_abi::sync::lock;
use tux_abi::text::normalize_arabic;
use tux_abi::Package;

/// See `tux_packagekit::BACKEND_MARKER`.
pub const BACKEND_MARKER: &str = "tux-backend-marker:flatpak";

#[derive(Debug, Default)]
pub struct FlatpakManager {
    env: FlatpakEnv,
    probe_cache: Mutex<Option<bool>>,
    catalog_cache: Mutex<Option<Arc<CatalogSnapshot>>>,
    details_cache: Mutex<HashMap<String, SecondPackageDetails>>,
}

impl FlatpakManager {
    /// Construct without running any subprocess (`DOCS/FLATPAK.md` 4.1).
    pub fn new() -> Self {
        log::trace!("{}", BACKEND_MARKER);
        Self::with_env(FlatpakEnv::default())
    }

    pub fn with_env(env: FlatpakEnv) -> Self {
        log::trace!("{}", BACKEND_MARKER);
        Self {
            env,
            probe_cache: Mutex::new(None),
            catalog_cache: Mutex::new(None),
            details_cache: Mutex::new(HashMap::new()),
        }
    }

    fn ensure_usable(&self, refresh: bool) -> Result<(), SecondManagerError> {
        if !self.binary_exists() {
            *lock(&self.probe_cache) = Some(false);
            return Err(SecondManagerError::Unavailable);
        }
        if !refresh {
            if let Some(ok) = *lock(&self.probe_cache) {
                return if ok {
                    Ok(())
                } else {
                    Err(SecondManagerError::Unavailable)
                };
            }
        }
        let cap = run_query(&self.env, None, &["--version".into()], QUERY_TIMEOUT);
        let ok = cap.as_ref().is_ok_and(|c| c.success());
        *lock(&self.probe_cache) = Some(ok);
        if ok {
            Ok(())
        } else {
            Err(SecondManagerError::Unavailable)
        }
    }

    fn binary_exists(&self) -> bool {
        if self.env.flatpak_bin.is_absolute() {
            self.env.flatpak_bin.is_file()
        } else {
            in_path(self.env.flatpak_bin.to_string_lossy().as_ref())
        }
    }

    fn catalog(&self) -> Arc<CatalogSnapshot> {
        let mut guard = lock(&self.catalog_cache);
        if let Some(c) = guard.as_ref() {
            return c.clone();
        }
        let snap = Arc::new(load_catalogs(&self.env));
        *guard = Some(snap.clone());
        snap
    }

    fn resolve_target_ref_args(
        &self,
        target: &SecondPackageTarget,
        branch_override: Option<&str>,
        arch_override: Option<&str>,
        is_runtime: bool,
    ) -> Result<Vec<String>, SecondManagerError> {
        validate_id(&target.native_id)?;
        let mut args = Vec::new();
        args.push(if is_runtime || target.kind != SecondPackageKind::App {
            "--runtime".into()
        } else {
            "--app".into()
        });
        let arch = arch_override.or(target.arch.as_deref());
        if let Some(a) = arch {
            if !a.is_empty() {
                validate_arch(a)?;
                args.push(format!("--arch={a}"));
            }
        }
        if let Some(remote) = target.origin.as_deref().filter(|s| !s.is_empty()) {
            validate_remote_name(remote)?;
            args.push(remote.to_string());
        }
        let branch = branch_override.or(target.branch.as_deref());
        if let Some(b) = branch.filter(|s| !s.is_empty()) {
            validate_branch(b)?;
            args.push(format!("{}/{}/{}", target.native_id, arch.unwrap_or(""), b));
        } else {
            args.push(target.native_id.clone());
        }
        Ok(args)
    }

    fn entry_to_package(
        entry: &CatalogEntry,
        installed: &[InstalledRecord],
        updates: &[SecondUpdate],
    ) -> Package {
        let id = match entry.kind {
            SecondPackageKind::App => second_package_id("flatpak", &entry.flatpak_id),
            SecondPackageKind::Runtime | SecondPackageKind::Addon => {
                second_runtime_id("flatpak", &entry.flatpak_id)
            }
        };
        let inst = installed.iter().find(|r| r.native_id == entry.flatpak_id);
        let upd = updates.iter().find(|u| u.target.native_id == entry.flatpak_id);
        let latest_ver = entry
            .releases
            .first()
            .map(|r| r.version.clone())
            .unwrap_or_default();
        let version = upd
            .map(|u| u.new_version.clone())
            .filter(|v| !v.is_empty())
            .or_else(|| (!latest_ver.is_empty()).then_some(latest_ver))
            .or_else(|| inst.map(|i| i.version.clone()))
            .unwrap_or_else(|| entry.branch.clone().unwrap_or_else(|| "stable".into()));

        let mut pkg = Package {
            name: id,
            title: if entry.name.is_empty() {
                entry.flatpak_id.clone()
            } else {
                entry.name.clone()
            },
            repo: format!("flatpak:{} ({})", entry.remote, entry.scope.label()),
            version,
            description: if entry.summary.is_empty() {
                entry.description.clone()
            } else {
                entry.summary.clone()
            },
            installed: inst.is_some(),
            installed_version: String::new(),
            update_available: false,
        };
        if let Some(i) = inst {
            let iv = if i.version.is_empty() {
                i.branch.clone()
            } else {
                i.version.clone()
            };
            pkg.set_installed_version(iv, upd.is_some());
        }
        pkg
    }

    fn installed_to_package(rec: &InstalledRecord, updates: &[SecondUpdate]) -> Package {
        let id = match rec.kind {
            SecondPackageKind::App => second_package_id("flatpak", &rec.native_id),
            SecondPackageKind::Runtime | SecondPackageKind::Addon => {
                second_runtime_id("flatpak", &rec.native_id)
            }
        };
        let upd = updates
            .iter()
            .find(|u| u.target.native_id == rec.native_id && u.target.scope.as_ref() == Some(&rec.scope));
        let version = upd
            .map(|u| u.new_version.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                if rec.version.is_empty() {
                    rec.branch.clone()
                } else {
                    rec.version.clone()
                }
            });
        let mut pkg = Package {
            name: id,
            title: if rec.name.is_empty() {
                rec.native_id.clone()
            } else {
                rec.name.clone()
            },
            repo: format!("flatpak:{} ({})", rec.origin, rec.scope.label()),
            version,
            description: String::new(),
            installed: true,
            installed_version: String::new(),
            update_available: false,
        };
        let iv = if rec.version.is_empty() {
            rec.branch.clone()
        } else {
            rec.version.clone()
        };
        pkg.set_installed_version(iv, upd.is_some());
        pkg
    }

    fn invalidate_all_caches(&self) {
        *lock(&self.catalog_cache) = None;
        lock(&self.details_cache).clear();
        invalidate_catalog_cache(&self.env.cache_root);
    }

    fn resolve_local_icon_for_entry(
        &self,
        native_id: &str,
        icon_name: Option<&str>,
    ) -> Vec<String> {
        let dirs = InstallationRoots::icon_search_dirs(&self.env);
        let mut names = Vec::new();
        if let Some(n) = icon_name.filter(|s| !s.is_empty()) {
            names.push(n.to_string());
        }
        names.push(format!("{native_id}.png"));
        names.push(format!("{native_id}.svg"));
        names.push(native_id.to_string());

        let mut found = Vec::new();
        for dir in dirs {
            for cand in &names {
                let p = dir.join(cand);
                if p.is_file() {
                    found.push(p.to_string_lossy().into_owned());
                } else if !cand.ends_with(".png") && !cand.ends_with(".svg") {
                    for ext in ["png", "svg"] {
                        let p2 = dir.join(format!("{cand}.{ext}"));
                        if p2.is_file() {
                            found.push(p2.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
        found
    }

    fn error_handle(&self, emit: TxEmitter, err: SecondManagerError) -> OperationHandle {
        emit_output(&emit, format!("{}\n", err.user_message()));
        let mut handle = OperationHandle::finished(-1);
        handle.set_second_error(err);
        handle
    }
}

impl SecondPackageManager for FlatpakManager {
    fn id(&self) -> &'static str {
        "flatpak"
    }

    fn display_name(&self) -> &'static str {
        "Flatpak"
    }

    fn description(&self) -> &'static str {
        "Browse and manage Flatpak apps and remotes next to your system packages."
    }

    fn is_available_on_this_system(&self) -> bool {
        if let Some(cached) = *lock(&self.probe_cache) {
            return cached;
        }
        self.binary_exists()
    }

    fn probe_status(&self, refresh: bool) -> (bool, Option<SecondManagerError>) {
        match self.ensure_usable(refresh) {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        }
    }

    fn capabilities(&self) -> SecondManagerCapabilities {
        // Report capabilities when binary exists/usable (DOCS/FLATPAK.md 3)
        let usable = self.is_available_on_this_system();
        SecondManagerCapabilities {
            search: usable,
            installed_list: usable,
            install: usable,
            remove: usable,
            updates: usable,
            details: usable,
            addons: usable,
            remotes: usable,
            upgrade: usable,
            local_install: usable,
            repair: usable,
            cleanup: usable,
            launch: usable,
            permissions: usable,
        }
    }

    fn search(&self, query: &str) -> Vec<Package> {
        self.search_with_options(query, None, None).unwrap_or_default()
    }

    fn search_with_options(
        &self,
        query: &str,
        remote: Option<&str>,
        scope: Option<&SecondPackageScope>,
    ) -> Result<Vec<Package>, SecondManagerError> {
        self.ensure_usable(false)?;
        let q_raw = query.trim();
        let q_norm = normalize_arabic(&q_raw.to_ascii_lowercase());
        let catalog = self.catalog();
        let installed = query_installed(&self.env, false).unwrap_or_default();

        if catalog.entries.is_empty() && installed.is_empty() {
            let rems = remotes::list_remotes(&self.env).unwrap_or_default();
            if rems.is_empty() {
                return Err(SecondManagerError::RemoteNotFound {
                    remote: String::new(),
                });
            }
            return Err(SecondManagerError::CatalogMissing);
        }

        // Rank & deduplicate by (flatpak_id, remote) while preserving multiple remotes
        let mut ranked: Vec<(i32, Package)> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();

        for entry in &catalog.entries {
            if entry.kind == SecondPackageKind::Addon {
                continue;
            }
            if let Some(r) = remote {
                if entry.remote != r {
                    continue;
                }
            }
            if let Some(sc) = scope {
                if &entry.scope != sc {
                    continue;
                }
            }
            let score = score_entry(entry, q_raw, &q_norm);
            if score <= 0 && !q_raw.is_empty() {
                continue;
            }
            seen_ids.insert(entry.flatpak_id.clone());
            ranked.push((score, Self::entry_to_package(entry, &installed, &[])));
        }

        // Include installed-only entries missing from catalog
        for rec in &installed {
            if let Some(r) = remote {
                if rec.origin != r {
                    continue;
                }
            }
            if let Some(sc) = scope {
                if &rec.scope != sc {
                    continue;
                }
            }
            if seen_ids.contains(&rec.native_id) {
                continue;
            }
            let id_low = rec.native_id.to_ascii_lowercase();
            let name_low = normalize_arabic(&rec.name.to_ascii_lowercase());
            let score = if q_raw.is_empty() {
                10
            } else if id_low == q_norm || name_low == q_norm {
                100
            } else if id_low.contains(&q_norm) || name_low.contains(&q_norm) {
                50
            } else {
                0
            };
            if score > 0 {
                ranked.push((score, Self::installed_to_package(rec, &[])));
            }
        }

        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
        Ok(ranked.into_iter().map(|(_, p)| p).collect())
    }

    fn discover_packages(
        &self,
        category: Option<&str>,
        remote: Option<&str>,
    ) -> Result<(Vec<Package>, Vec<(String, usize)>), SecondManagerError> {
        self.ensure_usable(false)?;
        let catalog = self.catalog();
        if catalog.entries.is_empty() {
            let rems = remotes::list_remotes(&self.env).unwrap_or_default();
            if rems.is_empty() {
                return Err(SecondManagerError::RemoteNotFound {
                    remote: String::new(),
                });
            }
            return Err(SecondManagerError::CatalogMissing);
        }
        let installed = query_installed(&self.env, false).unwrap_or_default();
        let categories = catalog.category_counts();

        let mut packages = Vec::new();
        let mut seen = HashSet::new();
        for entry in &catalog.entries {
            if entry.kind == SecondPackageKind::Addon {
                continue;
            }
            if let Some(r) = remote {
                if entry.remote != r {
                    continue;
                }
            }
            if let Some(cat) = category.filter(|c| !c.is_empty()) {
                if !entry.categories.iter().any(|c| c.eq_ignore_ascii_case(cat)) {
                    continue;
                }
            }
            let key = format!("{}:{}", entry.remote, entry.flatpak_id);
            if seen.insert(key) {
                packages.push(Self::entry_to_package(entry, &installed, &[]));
            }
        }
        Ok((packages, categories))
    }

    fn installed_list(&self) -> Vec<Package> {
        self.installed_with_options(false).unwrap_or_default()
    }

    fn installed_with_options(
        &self,
        include_runtimes: bool,
    ) -> Result<Vec<Package>, SecondManagerError> {
        self.ensure_usable(false)?;
        let installed = query_installed(&self.env, include_runtimes)?;
        let catalog = self.catalog();
        let mut out = Vec::with_capacity(installed.len());
        for rec in &installed {
            let mut pkg = Self::installed_to_package(rec, &[]);
            if let Some(cat) = catalog.entries.iter().find(|e| e.flatpak_id == rec.native_id) {
                if pkg.description.is_empty() {
                    pkg.description = cat.summary.clone();
                }
                if !cat.name.is_empty() {
                    pkg.title = cat.name.clone();
                }
            }
            out.push(pkg);
        }
        Ok(out)
    }

    fn details(&self, target: &SecondPackageTarget) -> Option<SecondPackageDetails> {
        if self.ensure_usable(false).is_err() || validate_id(&target.native_id).is_err() {
            return None;
        }
        let cache_key = format!(
            "{}:{}:{}",
            target.native_id,
            target.origin.as_deref().unwrap_or(""),
            target.scope.as_ref().map(|s| s.key()).unwrap_or("")
        );
        if let Some(cached) = lock(&self.details_cache).get(&cache_key) {
            return Some(cached.clone());
        }

        let catalog = self.catalog();
        let matching_entries: Vec<&CatalogEntry> = catalog
            .entries
            .iter()
            .filter(|e| e.flatpak_id == target.native_id || e.component_id == target.native_id)
            .collect();
        let preferred = target
            .origin
            .as_deref()
            .and_then(|orig| matching_entries.iter().find(|e| e.remote == orig).copied())
            .or_else(|| matching_entries.first().copied());

        let installed = query_installed(&self.env, true).unwrap_or_default();
        let inst_rows: Vec<&InstalledRecord> = installed
            .iter()
            .filter(|r| r.native_id == target.native_id)
            .collect();

        if preferred.is_none() && inst_rows.is_empty() {
            return None;
        }

        let primary_inst = target
            .scope
            .as_ref()
            .and_then(|sc| inst_rows.iter().find(|r| &r.scope == sc).copied())
            .or_else(|| inst_rows.first().copied());

        let is_runtime = target.kind != SecondPackageKind::App
            || preferred.is_some_and(|e| e.kind != SecondPackageKind::App)
            || primary_inst.is_some_and(|i| i.kind != SecondPackageKind::App);

        // Metadata for permissions & EOL
        let installed_meta = primary_inst.and_then(|inst| {
            load_installed_metadata_with_fallback(
                &self.env,
                &inst.scope,
                is_runtime,
                &inst.native_id,
                (!inst.arch.is_empty()).then_some(inst.arch.as_str()),
                (!inst.branch.is_empty()).then_some(inst.branch.as_str()),
            )
        });
        let remote_meta = preferred.and_then(|e| {
            load_remote_metadata_cached(
                &self.env,
                &e.scope,
                &e.remote,
                &e.flatpak_id,
                e.branch.as_deref(),
            )
        });

        let active_meta = installed_meta.as_ref().or(remote_meta.as_ref());
        let (permissions, permissions_malformed) = match active_meta {
            Some(m) => build_permissions(m),
            None => (Vec::new(), 0),
        };
        let permission_diff = match (installed_meta.as_ref(), remote_meta.as_ref()) {
            (Some(old_m), Some(new_m)) => diff_permissions(old_m, new_m),
            _ => Vec::new(),
        };

        let mut eol_info = preferred.and_then(|e| e.eol.clone());
        if eol_info.is_none() {
            eol_info = remote_meta.as_ref().and_then(eol::from_metadata);
        }
        if eol_info.is_none() {
            eol_info = installed_meta.as_ref().and_then(eol::from_metadata);
        }
        if eol_info.is_none() {
            eol_info = primary_inst.and_then(|i| eol::from_options_str(&i.options));
        }

        let addons = self.addons(target);

        let mut remotes_list: Vec<SecondPackageSource> = Vec::new();
        let mut seen_remotes: HashSet<(String, String)> = HashSet::new();
        for e in &matching_entries {
            let key = (e.remote.clone(), e.branch.clone().unwrap_or_default());
            if seen_remotes.insert(key) {
                remotes_list.push(SecondPackageSource {
                    remote: e.remote.clone(),
                    branch: e.branch.clone(),
                    arch: e.arch.clone(),
                    version: e.releases.first().map(|r| r.version.clone()),
                    download_size: None,
                    installed_size: None,
                    eol: e.eol.clone(),
                    verified: e.verified,
                    verified_method: e.verified_method.clone(),
                });
            }
        }
        for inst in &inst_rows {
            if !inst.origin.is_empty()
                && !remotes_list.iter().any(|r| r.remote == inst.origin)
            {
                remotes_list.push(SecondPackageSource {
                    remote: inst.origin.clone(),
                    branch: (!inst.branch.is_empty()).then(|| inst.branch.clone()),
                    arch: (!inst.arch.is_empty()).then(|| inst.arch.clone()),
                    version: (!inst.version.is_empty()).then(|| inst.version.clone()),
                    download_size: None,
                    installed_size: Some(inst.size_bytes),
                    eol: eol::from_options_str(&inst.options),
                    verified: false,
                    verified_method: None,
                });
            }
        }

        let installed_scopes: Vec<_> = inst_rows.iter().map(|r| r.to_installed_entry()).collect();
        let local_icon_paths = self.resolve_local_icon_for_entry(
            &target.native_id,
            preferred.and_then(|e| e.icon_name.as_deref()),
        );

        let details = SecondPackageDetails {
            target: SecondPackageTarget {
                manager: "flatpak".into(),
                native_id: target.native_id.clone(),
                component_id: preferred.map(|e| e.component_id.clone()),
                kind: if is_runtime {
                    if preferred.is_some_and(|e| e.kind == SecondPackageKind::Addon) {
                        SecondPackageKind::Addon
                    } else {
                        SecondPackageKind::Runtime
                    }
                } else {
                    SecondPackageKind::App
                },
                arch: target
                    .arch
                    .clone()
                    .or_else(|| primary_inst.map(|i| i.arch.clone()))
                    .or_else(|| preferred.and_then(|e| e.arch.clone())),
                branch: target
                    .branch
                    .clone()
                    .or_else(|| primary_inst.map(|i| i.branch.clone()))
                    .or_else(|| preferred.and_then(|e| e.branch.clone())),
                origin: target
                    .origin
                    .clone()
                    .or_else(|| primary_inst.map(|i| i.origin.clone()))
                    .or_else(|| preferred.map(|e| e.remote.clone())),
                scope: target
                    .scope
                    .clone()
                    .or_else(|| primary_inst.map(|i| i.scope.clone()))
                    .or_else(|| preferred.map(|e| e.scope.clone())),
            },
            name: preferred
                .map(|e| e.name.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| primary_inst.map(|i| i.name.clone()))
                .unwrap_or_else(|| target.native_id.clone()),
            summary: preferred.map(|e| e.summary.clone()).unwrap_or_default(),
            description: preferred
                .map(|e| e.description.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| preferred.map(|e| e.summary.clone()))
                .unwrap_or_default(),
            developer: preferred.map(|e| e.developer.clone()).unwrap_or_default(),
            categories: preferred.map(|e| e.categories.clone()).unwrap_or_default(),
            keywords: preferred.map(|e| e.keywords.clone()).unwrap_or_default(),
            icon_name: preferred.and_then(|e| e.icon_name.clone()),
            icon_path: local_icon_paths.first().cloned(),
            icon_url: preferred.and_then(|e| e.icon_url.clone()),
            local_icon_paths,
            screenshots: preferred.map(|e| e.screenshots.clone()).unwrap_or_default(),
            releases: preferred.map(|e| e.releases.clone()).unwrap_or_default(),
            urls: preferred.map(|e| e.urls.clone()).unwrap_or_default(),
            verified: preferred.is_some_and(|e| e.verified),
            verified_method: preferred.and_then(|e| e.verified_method.clone()),
            bundle_ref: preferred.and_then(|e| e.bundle_ref.clone()),
            remotes: remotes_list,
            installed_scopes,
            permissions,
            permissions_malformed,
            permission_diff,
            addons,
            eol: eol_info,
            available_update: None,
            runtime: preferred
                .and_then(|e| e.runtime.clone())
                .or_else(|| active_meta.and_then(|m| m.runtime().map(String::from)))
                .or_else(|| primary_inst.and_then(|i| i.runtime.clone())),
            license: preferred.and_then(|e| e.license.clone()),
            metadata_missing_catalog: preferred.is_none(),
        };

        let mut cache = lock(&self.details_cache);
        if cache.len() >= 24 {
            cache.clear();
        }
        cache.insert(cache_key, details.clone());
        Some(details)
    }

    fn addons(&self, target: &SecondPackageTarget) -> Vec<Package> {
        if self.ensure_usable(false).is_err() || validate_id(&target.native_id).is_err() {
            return Vec::new();
        }
        let catalog = self.catalog();
        let installed = query_installed(&self.env, true).unwrap_or_default();
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        for e in &catalog.entries {
            if e.kind != SecondPackageKind::Addon {
                continue;
            }
            let matches_parent = e.extends.iter().any(|p| p == &target.native_id);
            if !matches_parent {
                continue;
            }
            if !seen.insert((e.remote.clone(), e.flatpak_id.clone())) {
                continue;
            }
            out.push(Self::entry_to_package(e, &installed, &[]));
        }
        out
    }

    fn updates(&self) -> Result<Vec<SecondUpdate>, SecondManagerError> {
        self.ensure_usable(false)?;
        let mut ups = query_updates(&self.env)?;
        for u in &mut ups {
            let scope = u.target.scope.as_ref().unwrap_or(&SecondPackageScope::User);
            let is_rt = u.target.kind != SecondPackageKind::App;
            let old_m = load_installed_metadata_with_fallback(
                &self.env,
                scope,
                is_rt,
                &u.target.native_id,
                u.target.arch.as_deref(),
                u.target.branch.as_deref(),
            );
            let new_m = u.target.origin.as_deref().and_then(|r| {
                load_remote_metadata_cached(
                    &self.env,
                    scope,
                    r,
                    &u.target.native_id,
                    u.target.branch.as_deref(),
                )
            });
            if let (Some(om), Some(nm)) = (old_m.as_ref(), new_m.as_ref()) {
                u.permission_diff = diff_permissions(om, nm);
            }
        }
        Ok(ups)
    }

    fn remotes(&self) -> Result<Vec<SecondRemote>, SecondManagerError> {
        self.ensure_usable(false)?;
        remotes::list_remotes(&self.env)
    }

    fn preview_local_file(&self, path: &Path) -> SecondLocalFile {
        remotes::preview_local_file(path)
    }

    fn list_unused(
        &self,
        scope: &SecondPackageScope,
    ) -> Result<Vec<SecondPackageTarget>, SecondManagerError> {
        self.ensure_usable(false)?;
        installed::list_unused_refs(&self.env, scope)
    }

    fn resolve_icon_paths(&self, native_id: &str) -> (Vec<String>, Option<String>) {
        let catalog = self.catalog();
        let entry = catalog
            .entries
            .iter()
            .find(|e| e.flatpak_id == native_id || e.component_id == native_id);
        let local = self.resolve_local_icon_for_entry(
            native_id,
            entry.and_then(|e| e.icon_name.as_deref()),
        );
        let url = entry.and_then(|e| e.icon_url.clone());
        (local, url)
    }

    fn install(&self, native_id: &str, emit: TxEmitter) -> OperationHandle {
        let target = SecondPackageTarget {
            manager: "flatpak".into(),
            native_id: native_id.into(),
            ..Default::default()
        };
        self.install_with(&target, &SecondInstallOptions::default(), emit)
    }

    fn remove(&self, native_id: &str, emit: TxEmitter) -> OperationHandle {
        let target = SecondPackageTarget {
            manager: "flatpak".into(),
            native_id: native_id.into(),
            ..Default::default()
        };
        self.remove_with(&target, &SecondRemoveOptions::default(), emit)
    }

    fn install_with(
        &self,
        request: &SecondPackageTarget,
        options: &SecondInstallOptions,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        if let Some(local) = options.local_file.as_deref() {
            return self.local_install(local, options, emit);
        }
        let scope = options
            .scope
            .clone()
            .or_else(|| request.scope.clone())
            .unwrap_or(SecondPackageScope::User);

        let mut resolved = request.clone();
        if resolved.origin.is_none() {
            resolved.origin = options.remote.clone();
        }
        if resolved.origin.is_none() {
            // Look up in catalog by id or friendly name (DOCS/FLATPAK.md 4.5)
            let catalog = self.catalog();
            if let Some(found) = catalog.entries.iter().find(|e| {
                e.flatpak_id == resolved.native_id
                    || e.component_id == resolved.native_id
                    || e.name.eq_ignore_ascii_case(&resolved.native_id)
            }) {
                resolved.native_id = found.flatpak_id.clone();
                resolved.origin = Some(found.remote.clone());
                if resolved.branch.is_none() {
                    resolved.branch = found.branch.clone();
                }
                if found.kind != SecondPackageKind::App {
                    resolved.kind = found.kind;
                }
            }
        }
        if resolved.origin.is_none() {
            // Fall back to the first enabled remote in the target scope
            if let Ok(rems) = remotes::list_remotes_in_scope(&self.env, &scope) {
                if let Some(first) = rems.into_iter().find(|r| !r.disabled) {
                    resolved.origin = Some(first.name);
                }
            }
        }
        if resolved.origin.as_deref().is_none_or(str::is_empty) {
            return self.error_handle(
                emit,
                SecondManagerError::RemoteNotFound {
                    remote: String::new(),
                },
            );
        }

        let ref_args = match self.resolve_target_ref_args(
            &resolved,
            options.branch.as_deref(),
            options.arch.as_deref(),
            options.runtime,
        ) {
            Ok(a) => a,
            Err(e) => return self.error_handle(emit, e),
        };

        let mut args = vec![
            "install".to_string(),
            "-y".to_string(),
            "--noninteractive".to_string(),
        ];
        args.extend(ref_args);
        spawn_transaction(self.env.clone(), scope, args, emit, None)
    }

    fn remove_with(
        &self,
        target: &SecondPackageTarget,
        options: &SecondRemoveOptions,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        if let Err(e) = validate_id(&target.native_id) {
            return self.error_handle(emit, e);
        }

        let installed = query_installed(&self.env, true).unwrap_or_default();
        let matching: Vec<&InstalledRecord> = installed
            .iter()
            .filter(|r| r.native_id == target.native_id)
            .collect();

        let scope = if let Some(sc) = options.scope.clone().or_else(|| target.scope.clone()) {
            sc
        } else if matching.len() == 1 {
            matching[0].scope.clone()
        } else if matching.is_empty() {
            return self.error_handle(
                emit,
                SecondManagerError::NotFound {
                    detail: format!("{} is not installed", target.native_id),
                },
            );
        } else {
            return self.error_handle(
                emit,
                SecondManagerError::InvalidInput {
                    detail: format!(
                        "{} is installed in multiple scopes; choose User or System.",
                        target.native_id
                    ),
                },
            );
        };

        let is_rt = target.kind != SecondPackageKind::App
            || matching
                .iter()
                .find(|r| r.scope == scope)
                .is_some_and(|r| r.kind != SecondPackageKind::App);

        let mut args = vec![
            "uninstall".to_string(),
            "-y".to_string(),
            "--noninteractive".to_string(),
            if is_rt { "--runtime" } else { "--app" }.to_string(),
        ];
        if options.delete_data {
            args.push("--delete-data".to_string());
        }
        if options.remove_unused {
            args.push("--unused".to_string());
        }
        if let Some(a) = target.arch.as_deref().filter(|s| !s.is_empty()) {
            if let Err(e) = validate_arch(a) {
                return self.error_handle(emit, e);
            }
            args.push(format!("--arch={a}"));
        }
        args.push(target.native_id.clone());
        if let Some(b) = target.branch.as_deref().filter(|s| !s.is_empty()) {
            if let Err(e) = validate_branch(b) {
                return self.error_handle(emit, e);
            }
            args.push(b.to_string());
        }

        spawn_transaction(self.env.clone(), scope, args, emit, None)
    }

    fn update(&self, target: &SecondPackageTarget, emit: TxEmitter) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        if let Err(e) = validate_id(&target.native_id) {
            return self.error_handle(emit, e);
        }
        let scope = target
            .scope
            .clone()
            .unwrap_or(SecondPackageScope::User);
        let mut args = vec![
            "update".to_string(),
            "-y".to_string(),
            "--noninteractive".to_string(),
            if target.kind == SecondPackageKind::App {
                "--app".to_string()
            } else {
                "--runtime".to_string()
            },
        ];
        if let Some(a) = target.arch.as_deref().filter(|s| !s.is_empty()) {
            if let Err(e) = validate_arch(a) {
                return self.error_handle(emit, e);
            }
            args.push(format!("--arch={a}"));
        }
        args.push(target.native_id.clone());
        if let Some(b) = target.branch.as_deref().filter(|s| !s.is_empty()) {
            if let Err(e) = validate_branch(b) {
                return self.error_handle(emit, e);
            }
            args.push(b.to_string());
        }
        spawn_transaction(self.env.clone(), scope, args, emit, None)
    }

    fn upgrade_all(
        &self,
        scope: Option<&SecondPackageScope>,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }

        let scopes: Vec<SecondPackageScope> = match scope {
            Some(sc) => vec![sc.clone()],
            None => vec![SecondPackageScope::User, SecondPackageScope::System],
        };
        let env = self.env.clone();
        let updates = self.updates().unwrap_or_default();

        // Run EOL replacements first, then per-scope `flatpak update -y --noninteractive`,
        // continuing on remaining scopes/upgrades if one replacement fails (DOCS/FLATPAK.md 4.7).
        let join = std::thread::spawn(move || {
            let mut overall_code = 0i32;
            let mut eol_items: Vec<&SecondUpdate> = updates
                .iter()
                .filter(|u| {
                    u.eol.is_some()
                        && u.target
                            .scope
                            .as_ref()
                            .is_some_and(|s| scopes.contains(s))
                })
                .collect();
            eol_items.sort_by(|a, b| a.name.cmp(&b.name));

            for item in &eol_items {
                if let Some(eol) = &item.eol {
                    emit_output(
                        &emit,
                        format!(
                            "[EOL] {} ({}): {}\n",
                            item.name, item.target.native_id, eol.message
                        ),
                    );
                    if let Some(repl) = &eol.rebase_to {
                        let repl_id = eol::replacement_target(&item.target, repl).native_id;
                        if validate_ref_or_id(&repl_id).is_ok() {
                            let sc = item
                                .target
                                .scope
                                .clone()
                                .unwrap_or(SecondPackageScope::User);
                            emit_output(
                                &emit,
                                format!("Attempting rebase/update for {} -> {}...\n", item.target.native_id, repl),
                            );
                            let h = spawn_transaction(
                                env.clone(),
                                sc,
                                vec![
                                    "update".into(),
                                    "-y".into(),
                                    "--noninteractive".into(),
                                    item.target.native_id.clone(),
                                ],
                                emit.clone(),
                                None,
                            );
                            let (c, _) = h.wait_result();
                            if c != 0 {
                                emit_output(
                                    &emit,
                                    format!(
                                        "Replacement for {} exited with {c}; continuing remaining upgrades.\n",
                                        item.target.native_id
                                    ),
                                );
                                overall_code = c;
                            }
                        }
                    }
                }
            }

            let total = scopes.len().max(1) as f64;
            for (idx, sc) in scopes.into_iter().enumerate() {
                emit_output(
                    &emit,
                    format!("Upgrading Flatpak {} scope...\n", sc.label()),
                );
                let h = spawn_transaction(
                    env.clone(),
                    sc,
                    vec!["update".into(), "-y".into(), "--noninteractive".into()],
                    emit.clone(),
                    None,
                );
                let (c, _) = h.wait_result();
                if c != 0 {
                    overall_code = c;
                }
                emit_progress(&emit, ((idx + 1) as f64) / total);
            }
            overall_code
        });
        OperationHandle::spawned(join)
    }

    fn refresh_catalogs(
        &self,
        scope: Option<&SecondPackageScope>,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        let target_scope = scope.cloned().unwrap_or(SecondPackageScope::User);
        let cache_root = self.env.cache_root.clone();
        spawn_transaction(
            self.env.clone(),
            target_scope,
            vec![
                "update".into(),
                "--appstream".into(),
                "-y".into(),
                "--noninteractive".into(),
            ],
            emit,
            Some(Box::new(move || invalidate_catalog_cache(&cache_root))),
        )
    }

    fn add_remote(
        &self,
        name: &str,
        url: &str,
        scope: &SecondPackageScope,
        gpg_verify: bool,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        remotes::add_remote(
            self.env.clone(),
            name,
            url,
            scope.clone(),
            gpg_verify,
            emit,
        )
    }

    fn remove_remote(
        &self,
        name: &str,
        scope: &SecondPackageScope,
        force: bool,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        remotes::remove_remote(self.env.clone(), name, scope.clone(), force, emit)
    }

    fn modify_remote_url(
        &self,
        name: &str,
        new_url: &str,
        scope: &SecondPackageScope,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        remotes::modify_remote_url(self.env.clone(), name, new_url, scope.clone(), emit)
    }

    fn modify_remote(
        &self,
        name: &str,
        new_name: &str,
        new_url: &str,
        scope: &SecondPackageScope,
        gpg_verify: Option<bool>,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        remotes::modify_remote(
            self.env.clone(),
            name,
            new_name,
            new_url,
            scope.clone(),
            gpg_verify,
            emit,
        )
    }

    fn local_install(
        &self,
        path: &Path,
        options: &SecondInstallOptions,
        emit: TxEmitter,
    ) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        let canonical = match validate_local_file(path, &[".flatpakref", ".flatpak"]) {
            Ok(p) => p,
            Err(e) => return self.error_handle(emit, e),
        };
        let preview = remotes::preview_local_file(&canonical);
        if let Some(err) = preview.validation_error {
            return self.error_handle(emit, SecondManagerError::InvalidInput { detail: err });
        }

        let scope = options
            .scope
            .clone()
            .unwrap_or(SecondPackageScope::User);
        let mut args = vec![
            "install".to_string(),
            "-y".to_string(),
            "--noninteractive".to_string(),
        ];
        let lower = canonical.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".flatpakref") {
            if !options.confirm_remote && preview.runtime_repo.is_some() {
                return self.error_handle(
                    emit,
                    SecondManagerError::InvalidInput {
                        detail: "Installing a .flatpakref that adds a remote requires explicit remote confirmation.".into(),
                    },
                );
            }
            args.push("--from".to_string());
        } else {
            args.push("--bundle".to_string());
        }
        args.push(canonical.to_string_lossy().into_owned());
        spawn_transaction(self.env.clone(), scope, args, emit, None)
    }

    fn repair(&self, scope: &SecondPackageScope, emit: TxEmitter) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        spawn_transaction(
            self.env.clone(),
            scope.clone(),
            vec!["repair".into()],
            emit,
            None,
        )
    }

    fn cleanup_unused(&self, scope: &SecondPackageScope, emit: TxEmitter) -> OperationHandle {
        if let Err(e) = self.ensure_usable(false) {
            return self.error_handle(emit, e);
        }
        spawn_transaction(
            self.env.clone(),
            scope.clone(),
            vec![
                "uninstall".into(),
                "--unused".into(),
                "-y".into(),
                "--noninteractive".into(),
            ],
            emit,
            None,
        )
    }

    fn launch(&self, target: &SecondPackageTarget) -> Result<(), SecondManagerError> {
        self.ensure_usable(false)?;
        validate_id(&target.native_id)?;
        let mut args = vec!["run".to_string()];
        if let Some(sc) = &target.scope {
            args.push(cli::scope_flag(sc)?);
        }
        if let Some(b) = target.branch.as_deref().filter(|s| !s.is_empty()) {
            validate_branch(b)?;
            args.push(format!("--branch={b}"));
        }
        if let Some(a) = target.arch.as_deref().filter(|s| !s.is_empty()) {
            validate_arch(a)?;
            args.push(format!("--arch={a}"));
        }
        args.push(target.native_id.clone());

        let mut child = Command::new(&self.env.flatpak_bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SecondManagerError::CommandFailed {
                detail: format!("failed to launch {}: {e}", target.native_id),
            })?;

        // Check quickly for immediate CLI failure, otherwise reap in background
        std::thread::sleep(std::time::Duration::from_millis(120));
        match child.try_wait() {
            Ok(Some(st)) if !st.success() => {
                let mut err = String::new();
                if let Some(mut se) = child.stderr.take() {
                    use std::io::Read;
                    let _ = se.read_to_string(&mut err);
                }
                Err(classify_cli_failure(&err, st.code(), false, false))
            }
            _ => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                Ok(())
            }
        }
    }

    fn kill(&self, target: &SecondPackageTarget) -> Result<(), SecondManagerError> {
        self.ensure_usable(false)?;
        validate_id(&target.native_id)?;
        let cap = run_query(
            &self.env,
            None,
            &["kill".into(), target.native_id.clone()],
            QUERY_TIMEOUT,
        )?;
        if cap.success() {
            Ok(())
        } else {
            Err(classify_cli_failure(
                &cap.stderr,
                cap.code,
                cap.timed_out,
                false,
            ))
        }
    }

    fn invalidate_caches(&self) {
        self.invalidate_all_caches();
    }

    fn shed_caches(&self) {
        *lock(&self.catalog_cache) = None;
        lock(&self.details_cache).clear();
    }
}

fn score_entry(entry: &CatalogEntry, q_raw: &str, q_norm: &str) -> i32 {
    if q_raw.is_empty() {
        return 10;
    }
    let id_low = entry.flatpak_id.to_ascii_lowercase();
    let comp_low = entry.component_id.to_ascii_lowercase();
    let name_low = normalize_arabic(&entry.name.to_ascii_lowercase());
    let sum_low = normalize_arabic(&entry.summary.to_ascii_lowercase());
    let desc_low = normalize_arabic(&entry.description.to_ascii_lowercase());
    let dev_low = normalize_arabic(&entry.developer.to_ascii_lowercase());
    let remote_low = entry.remote.to_ascii_lowercase();
    let has = |needle: &str| {
        id_low.contains(needle)
            || comp_low.contains(needle)
            || name_low.contains(needle)
            || sum_low.contains(needle)
            || desc_low.contains(needle)
            || dev_low.contains(needle)
            || remote_low.contains(needle)
            || entry
                .keywords
                .iter()
                .any(|k| normalize_arabic(&k.to_ascii_lowercase()).contains(needle))
            || entry
                .categories
                .iter()
                .any(|c| normalize_arabic(&c.to_ascii_lowercase()).contains(needle))
    };

    // Every whitespace-separated word must match; best score for the full query.
    let tokens: Vec<String> = q_norm
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect();
    if tokens.is_empty() || !tokens.iter().all(|t| has(t)) {
        return 0;
    }

    let mut score = 0;
    if id_low == q_norm || comp_low == q_norm {
        score += 200;
    } else if name_low == q_norm {
        score += 180;
    } else if id_low.starts_with(q_norm) || name_low.starts_with(q_norm) {
        score += 140;
    } else if id_low.contains(q_norm) || name_low.contains(q_norm) {
        score += 100;
    } else {
        score += 40;
    }
    if tokens.len() > 1 {
        score += 5 * tokens.len() as i32;
    }
    score
}

/// Public helper for tests: build `BTreeMap` summary without running external processes.
#[allow(dead_code)]
fn _keep_btreemap_used() -> BTreeMap<String, usize> {
    BTreeMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn make_fake_cli_env(prefix: &str) -> (std::path::PathBuf, FlatpakEnv) {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("user/appstream/flathub/x86_64/active")).unwrap();
        fs::create_dir_all(dir.join("system")).unwrap();
        fs::create_dir_all(dir.join("cache")).unwrap();

        let catalog_xml = r#"<?xml version="1.0"?>
<components>
  <component type="desktop-application">
    <id>org.mozilla.firefox</id>
    <name>Firefox</name>
    <summary>Web Browser</summary>
    <categories><category>Network</category></categories>
    <bundle type="flatpak">app/org.mozilla.firefox/x86_64/stable</bundle>
  </component>
</components>"#;
        fs::write(
            dir.join("user/appstream/flathub/x86_64/active/appstream.xml"),
            catalog_xml,
        )
        .unwrap();

        let fake_fp = dir.join("fake-flatpak");
        let log_file = dir.join("argv.log");
        let script = format!(
            "#!/bin/sh\n\
             echo \"FP:$*\" >> \"{}\"\n\
             case \"$1\" in\n\
               --version) echo \"Flatpak 1.18.0\"; exit 0 ;;\n\
               remotes) printf 'flathub\\tFlathub\\thttps://dl.flathub.org/repo/\\tuser\\n'; exit 0 ;;\n\
               list) printf 'org.mozilla.firefox\\tFirefox\\t135.0\\tstable\\tx86_64\\tflathub\\t200 MB\\tc1\\tc1\\torg.freedesktop.Platform/x86_64/24.08\\tcurrent\\n'; exit 0 ;;\n\
               remote-ls) printf 'org.mozilla.firefox\\tFirefox\\t136.0\\tstable\\tx86_64\\tflathub\\tc2\\tapp/org.mozilla.firefox/x86_64/stable\\teol=Deprecated,eol-rebase=org.mozilla.firefox.esr\\n'; exit 0 ;;\n\
               install|update|uninstall|repair|remote-add|remote-delete|remote-modify) echo 'Installing 50%'; echo '100%'; exit 0 ;;\n\
             esac\n",
            log_file.display()
        );
        fs::write(&fake_fp, script).unwrap();
        let mut p = fs::metadata(&fake_fp).unwrap().permissions();
        p.set_mode(0o755);
        fs::set_permissions(&fake_fp, p).unwrap();

        let fake_pk = dir.join("fake-pkexec");
        let pk_script = format!(
            "#!/bin/sh\n\
             echo \"PK:$*\" >> \"{}\"\n\
             shift\n\
             exec \"$@\"\n",
            log_file.display()
        );
        fs::write(&fake_pk, pk_script).unwrap();
        let mut p2 = fs::metadata(&fake_pk).unwrap().permissions();
        p2.set_mode(0o755);
        fs::set_permissions(&fake_pk, p2).unwrap();

        let env = FlatpakEnv {
            flatpak_bin: fake_fp,
            pkexec_bin: fake_pk,
            user_root: dir.join("user"),
            system_root: dir.join("system"),
            cache_root: dir.join("cache"),
            is_root_override: Some(false),
        };
        (dir, env)
    }

    #[test]
    fn fake_cli_queries_and_scope_elevation_work() {
        let (dir, env) = make_fake_cli_env("tux-fp-mgr");
        let mgr = FlatpakManager::with_env(env);
        assert!(mgr.info().implemented);

        let found = mgr.search("firefox");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "flatpak:org.mozilla.firefox");
        assert!(found[0].installed);

        let updates = mgr.updates().unwrap();
        assert_eq!(updates.len(), 2); // User + System fake returned same fixture
        assert!(updates[0].eol.is_some());

        // User install: direct flatpak --user
        let emit: TxEmitter = Arc::new(|_| {});
        let (code, err) = mgr
            .install_with(
                &SecondPackageTarget {
                    manager: "flatpak".into(),
                    native_id: "org.mozilla.firefox".into(),
                    origin: Some("flathub".into()),
                    ..Default::default()
                },
                &SecondInstallOptions {
                    scope: Some(SecondPackageScope::User),
                    ..Default::default()
                },
                emit.clone(),
            )
            .wait_result();
        assert_eq!(code, 0);
        assert!(err.is_none());

        // System install: elevated via pkexec
        let (code2, err2) = mgr
            .install_with(
                &SecondPackageTarget {
                    manager: "flatpak".into(),
                    native_id: "org.mozilla.firefox".into(),
                    origin: Some("flathub".into()),
                    ..Default::default()
                },
                &SecondInstallOptions {
                    scope: Some(SecondPackageScope::System),
                    ..Default::default()
                },
                emit,
            )
            .wait_result();
        assert_eq!(code2, 0);
        assert!(err2.is_none());

        let log = fs::read_to_string(dir.join("argv.log")).unwrap();
        assert!(log.contains("FP:install --user -y --noninteractive"));
        assert!(log.contains("PK:env LC_ALL=C LANG=C"));
        assert!(log.contains("FP:install --system -y --noninteractive"));
        let _ = fs::remove_dir_all(&dir);
    }
}
