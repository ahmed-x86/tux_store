//! Installed Flatpak queries, updates queries, unused refs, and remote-info metadata fallback.

use super::cli::{run_query, validate_id, FlatpakEnv, QUERY_TIMEOUT, REMOTE_QUERY_TIMEOUT};
use super::eol;
use super::error::classify_cli_failure;
use super::metadata::{parse_ini, read_installed_metadata, ParsedMetadata};
use std::collections::HashSet;
use tux_abi::second_package_manager::{
    SecondInstalledEntry, SecondManagerError, SecondPackageKind, SecondPackageScope,
    SecondPackageTarget, SecondUpdate,
};

#[derive(Debug, Clone)]
pub struct InstalledRecord {
    pub native_id: String,
    pub name: String,
    pub version: String,
    pub branch: String,
    pub arch: String,
    pub origin: String,
    pub scope: SecondPackageScope,
    pub size_bytes: u64,
    pub active_commit: Option<String>,
    pub latest_commit: Option<String>,
    pub runtime: Option<String>,
    pub kind: SecondPackageKind,
    pub options: String,
}

impl InstalledRecord {
    pub fn to_installed_entry(&self) -> SecondInstalledEntry {
        SecondInstalledEntry {
            scope: self.scope.clone(),
            origin: self.origin.clone(),
            branch: self.branch.clone(),
            arch: self.arch.clone(),
            version: self.version.clone(),
            commit: self.active_commit.clone(),
            installed_size: self.size_bytes,
            kind: self.kind,
            eol: eol::from_options_str(&self.options),
        }
    }
}

pub fn query_installed(
    env: &FlatpakEnv,
    include_runtimes: bool,
) -> Result<Vec<InstalledRecord>, SecondManagerError> {
    let mut out = Vec::new();
    let mut any_ok = false;
    let mut last_err = None;

    for scope in [SecondPackageScope::User, SecondPackageScope::System] {
        match query_installed_in_scope(env, &scope, false) {
            Ok(mut apps) => {
                any_ok = true;
                out.append(&mut apps);
            }
            Err(e) => {
                if e == SecondManagerError::Unavailable {
                    return Err(e);
                }
                last_err = Some(e);
            }
        }
        if include_runtimes {
            if let Ok(mut runtimes) = query_installed_in_scope(env, &scope, true) {
                any_ok = true;
                out.append(&mut runtimes);
            }
        }
    }
    if any_ok {
        Ok(out)
    } else if let Some(err) = last_err {
        Err(err)
    } else {
        Ok(Vec::new())
    }
}

pub fn query_installed_in_scope(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
    runtimes: bool,
) -> Result<Vec<InstalledRecord>, SecondManagerError> {
    let kind_flag = if runtimes { "--runtime" } else { "--app" };
    let default_kind = if runtimes {
        SecondPackageKind::Runtime
    } else {
        SecondPackageKind::App
    };

    let args = vec![
        "list".into(),
        kind_flag.into(),
        "--columns=application:f,name:f,version:f,branch:f,arch:f,origin:f,size:f,active:f,latest:f,runtime:f,options:f".into(),
    ];
    let cap = run_query(env, Some(scope), &args, QUERY_TIMEOUT)?;
    if cap.success() {
        return Ok(parse_list_columns(&cap.stdout, scope, default_kind));
    }

    // Fallback: simpler column set without :f / active / latest / runtime / options
    let args2 = vec![
        "list".into(),
        kind_flag.into(),
        "--columns=application,name,version,branch,arch,origin".into(),
    ];
    let cap2 = run_query(env, Some(scope), &args2, QUERY_TIMEOUT)?;
    if cap2.success() {
        log::info!(target: "tux-flatpak", "flatpak list fell back to basic column set");
        return Ok(parse_list_columns(&cap2.stdout, scope, default_kind));
    }

    // Fallback: default plain output + per-ref `flatpak info` enrichment
    let args3 = vec!["list".into(), kind_flag.into()];
    let cap3 = run_query(env, Some(scope), &args3, QUERY_TIMEOUT)?;
    if cap3.success() {
        log::info!(target: "tux-flatpak", "flatpak list fell back to plain table + flatpak info");
        return Ok(parse_list_plain_with_info(env, &cap3.stdout, scope, default_kind));
    }

    Err(classify_cli_failure(
        &cap3.stderr,
        cap3.code,
        cap3.timed_out,
        false,
    ))
}

pub fn query_updates(env: &FlatpakEnv) -> Result<Vec<SecondUpdate>, SecondManagerError> {
    let installed = query_installed(env, true).unwrap_or_default();
    let mut out = Vec::new();
    let mut any_ok = false;
    let mut last_err = None;

    for scope in [SecondPackageScope::User, SecondPackageScope::System] {
        match query_updates_in_scope(env, &scope, &installed) {
            Ok(mut ups) => {
                any_ok = true;
                out.append(&mut ups);
            }
            Err(e) => {
                if e == SecondManagerError::Unavailable {
                    return Err(e);
                }
                last_err = Some(e);
            }
        }
    }

    eol::sort_eol_first(&mut out);
    if any_ok {
        Ok(out)
    } else if let Some(err) = last_err {
        Err(err)
    } else {
        Ok(Vec::new())
    }
}

fn query_updates_in_scope(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
    installed: &[InstalledRecord],
) -> Result<Vec<SecondUpdate>, SecondManagerError> {
    let args = vec![
        "remote-ls".into(),
        "--updates".into(),
        "--columns=application:f,name:f,version:f,branch:f,arch:f,origin:f,commit:f,ref:f,options:f".into(),
    ];
    let cap = run_query(env, Some(scope), &args, REMOTE_QUERY_TIMEOUT)?;
    let stdout = if cap.success() {
        cap.stdout
    } else {
        let fallback = vec!["remote-ls".into(), "--updates".into()];
        let cap2 = run_query(env, Some(scope), &fallback, REMOTE_QUERY_TIMEOUT)?;
        if !cap2.success() {
            return Err(classify_cli_failure(
                &cap2.stderr,
                cap2.code,
                cap2.timed_out,
                false,
            ));
        }
        cap2.stdout
    };

    let mut updates = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Application ID") || trimmed.starts_with("Name") {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
        if cols.is_empty() {
            continue;
        }
        let id = cols[0];
        if id.is_empty() {
            continue;
        }
        let name = cols.get(1).copied().filter(|s| !s.is_empty()).unwrap_or(id);
        let new_ver = cols.get(2).copied().unwrap_or("");
        let branch = cols.get(3).copied().filter(|s| !s.is_empty());
        let arch = cols.get(4).copied().filter(|s| !s.is_empty());
        let origin = cols.get(5).copied().filter(|s| !s.is_empty());
        let new_commit = cols.get(6).copied().filter(|s| !s.is_empty() && *s != "-").map(String::from);
        let ref_str = cols.get(7).copied().unwrap_or("");
        let options = cols.get(8).copied().unwrap_or("");

        let inst = installed.iter().find(|r| {
            r.scope == *scope
                && r.native_id == id
                && branch.map_or(true, |b| r.branch.is_empty() || r.branch == b)
        });
        let kind = if ref_str.starts_with("runtime/")
            || inst.is_some_and(|i| i.kind == SecondPackageKind::Runtime)
        {
            SecondPackageKind::Runtime
        } else {
            SecondPackageKind::App
        };
        let old_ver = inst
            .map(|i| i.version.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or("installed");
        let old_commit = inst.and_then(|i| i.active_commit.clone());
        let new_ver_display = if new_ver.is_empty() {
            new_commit
                .as_deref()
                .map(|c| c.chars().take(8).collect())
                .unwrap_or_else(|| "latest".into())
        } else {
            new_ver.to_string()
        };

        let target = SecondPackageTarget {
            manager: "flatpak".into(),
            native_id: id.to_string(),
            component_id: None,
            kind,
            arch: arch.map(String::from).or_else(|| inst.map(|i| i.arch.clone())),
            branch: branch.map(String::from).or_else(|| inst.map(|i| i.branch.clone())),
            origin: origin.map(String::from).or_else(|| inst.map(|i| i.origin.clone())),
            scope: Some(scope.clone()),
        };

        let mut eol_info = eol::from_options_str(options);
        if eol_info.is_none() {
            if let Some(meta) = read_installed_metadata(
                &env.root_for_scope(scope),
                kind != SecondPackageKind::App,
                id,
                target.arch.as_deref(),
                target.branch.as_deref(),
            ) {
                eol_info = eol::from_metadata(&meta);
            }
        }

        updates.push(SecondUpdate {
            target,
            name: name.to_string(),
            old_version: old_ver.to_string(),
            new_version: new_ver_display,
            old_commit,
            new_commit,
            eol: eol_info,
            permission_diff: Vec::new(),
        });
    }
    Ok(updates)
}

/// Read installed metadata via filesystem first, falling back to `flatpak info -m`.
pub fn load_installed_metadata_with_fallback(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
    is_runtime: bool,
    native_id: &str,
    arch: Option<&str>,
    branch: Option<&str>,
) -> Option<ParsedMetadata> {
    if let Some(m) =
        read_installed_metadata(&env.root_for_scope(scope), is_runtime, native_id, arch, branch)
    {
        return Some(m);
    }
    if validate_id(native_id).is_err() {
        return None;
    }
    let mut args = vec!["info".into(), "-m".into()];
    args.push(if is_runtime {
        "--runtime".into()
    } else {
        "--app".into()
    });
    if let Some(a) = arch {
        args.push(format!("--arch={a}"));
    }
    args.push(native_id.into());
    if let Some(b) = branch {
        args.push(b.into());
    }
    let cap = run_query(env, Some(scope), &args, QUERY_TIMEOUT).ok()?;
    if cap.success() && !cap.stdout.trim().is_empty() {
        Some(parse_ini(&cap.stdout))
    } else {
        None
    }
}

/// Read remote metadata via `flatpak remote-info -m --cached <remote> <ref>` (cached only, no network stall).
pub fn load_remote_metadata_cached(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
    remote: &str,
    native_id: &str,
    branch: Option<&str>,
) -> Option<ParsedMetadata> {
    if validate_id(native_id).is_err() {
        return None;
    }
    let mut args = vec![
        "remote-info".into(),
        "--cached".into(),
        "-m".into(),
        remote.into(),
        native_id.into(),
    ];
    if let Some(b) = branch {
        args.push(b.into());
    }
    let cap = run_query(env, Some(scope), &args, QUERY_TIMEOUT).ok()?;
    if cap.success() && !cap.stdout.trim().is_empty() {
        Some(parse_ini(&cap.stdout))
    } else {
        None
    }
}

/// Compute unused runtime refs in `scope` safely before running cleanup (DOCS/FLATPAK.md 4.5).
pub fn list_unused_refs(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
) -> Result<Vec<SecondPackageTarget>, SecondManagerError> {
    let apps = query_installed_in_scope(env, scope, false)?;
    let runtimes = query_installed_in_scope(env, scope, true)?;

    let mut used_runtimes: HashSet<String> = HashSet::new();
    for app in &apps {
        if let Some(rt) = &app.runtime {
            used_runtimes.insert(rt.clone());
            if let Some((id, _)) = rt.split_once('/') {
                used_runtimes.insert(id.to_string());
            }
        }
        if let Some(meta) = read_installed_metadata(
            &env.root_for_scope(scope),
            false,
            &app.native_id,
            Some(&app.arch),
            Some(&app.branch),
        ) {
            if let Some(rt) = meta.runtime() {
                used_runtimes.insert(rt.to_string());
                if let Some((id, _)) = rt.split_once('/') {
                    used_runtimes.insert(id.to_string());
                }
            }
        }
    }

    let mut unused = Vec::new();
    for rt in runtimes {
        if rt.options.contains("pinned") {
            continue;
        }
        let full = if !rt.arch.is_empty() && !rt.branch.is_empty() {
            format!("{}/{}/{}", rt.native_id, rt.arch, rt.branch)
        } else {
            rt.native_id.clone()
        };
        let is_used = used_runtimes.contains(&full)
            || used_runtimes.contains(&rt.native_id)
            || rt.native_id.ends_with(".Locale")
            || rt.native_id.contains(".Platform.GL")
            || rt.native_id.contains(".Platform.VAAPI")
            || rt.native_id.contains(".Platform.openh264");
        if !is_used {
            unused.push(SecondPackageTarget {
                manager: "flatpak".into(),
                native_id: rt.native_id,
                component_id: None,
                kind: SecondPackageKind::Runtime,
                arch: (!rt.arch.is_empty()).then_some(rt.arch),
                branch: (!rt.branch.is_empty()).then_some(rt.branch),
                origin: (!rt.origin.is_empty()).then_some(rt.origin),
                scope: Some(scope.clone()),
            });
        }
    }
    Ok(unused)
}

pub(crate) fn parse_list_columns(
    stdout: &str,
    scope: &SecondPackageScope,
    kind: SecondPackageKind,
) -> Vec<InstalledRecord> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
        let Some(id) = cols.first().copied().filter(|s| !s.is_empty()) else {
            continue;
        };
        if id.eq_ignore_ascii_case("Application ID") {
            continue;
        }
        let name = cols.get(1).copied().filter(|s| !s.is_empty()).unwrap_or(id);
        let version = cols.get(2).copied().filter(|s| *s != "-").unwrap_or("");
        let branch = cols.get(3).copied().filter(|s| *s != "-").unwrap_or("");
        let arch = cols.get(4).copied().filter(|s| *s != "-").unwrap_or("");
        let origin = cols.get(5).copied().filter(|s| *s != "-").unwrap_or("");
        let size_bytes = cols.get(6).copied().map(parse_human_size).unwrap_or(0);
        let active_commit = cols
            .get(7)
            .copied()
            .filter(|s| !s.is_empty() && *s != "-")
            .map(String::from);
        let latest_commit = cols
            .get(8)
            .copied()
            .filter(|s| !s.is_empty() && *s != "-")
            .map(String::from);
        let runtime = cols
            .get(9)
            .copied()
            .filter(|s| !s.is_empty() && *s != "-")
            .map(String::from);
        let options = cols.get(10).copied().unwrap_or("").to_string();

        out.push(InstalledRecord {
            native_id: id.to_string(),
            name: name.to_string(),
            version: version.to_string(),
            branch: branch.to_string(),
            arch: arch.to_string(),
            origin: origin.to_string(),
            scope: scope.clone(),
            size_bytes,
            active_commit,
            latest_commit,
            runtime,
            kind,
            options,
        });
    }
    out
}

fn parse_list_plain_with_info(
    env: &FlatpakEnv,
    stdout: &str,
    scope: &SecondPackageScope,
    kind: SecondPackageKind,
) -> Vec<InstalledRecord> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Name") {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
        let Some(first) = cols.first().copied().filter(|s| !s.is_empty()) else {
            continue;
        };
        let id = cols
            .iter()
            .find(|c| c.contains('.') && !c.contains(' '))
            .copied()
            .unwrap_or(first);
        let mut rec = InstalledRecord {
            native_id: id.to_string(),
            name: first.to_string(),
            version: cols.get(2).copied().unwrap_or("").to_string(),
            branch: cols.get(3).copied().unwrap_or("").to_string(),
            arch: String::new(),
            origin: cols.get(4).copied().unwrap_or("").to_string(),
            scope: scope.clone(),
            size_bytes: 0,
            active_commit: None,
            latest_commit: None,
            runtime: None,
            kind,
            options: String::new(),
        };
        if validate_id(id).is_ok() {
            if let Ok(cap) = run_query(env, Some(scope), &["info".into(), id.into()], QUERY_TIMEOUT) {
                if cap.success() {
                    enrich_record_from_info(&mut rec, &cap.stdout);
                }
            }
        }
        out.push(rec);
    }
    out
}

fn enrich_record_from_info(rec: &mut InstalledRecord, info_stdout: &str) {
    for line in info_stdout.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "origin" if !val.is_empty() => rec.origin = val.to_string(),
                "branch" if !val.is_empty() => rec.branch = val.to_string(),
                "arch" if !val.is_empty() => rec.arch = val.to_string(),
                "commit" if !val.is_empty() => rec.active_commit = Some(val.to_string()),
                "installed" => rec.size_bytes = parse_human_size(val),
                "runtime" if !val.is_empty() => rec.runtime = Some(val.to_string()),
                _ => {}
            }
        }
    }
}

/// Parse `"142.3 MB"`, `"1.2 GB"`, `"850 kB"`, `"142,3 MiB"` cleanly into bytes.
pub(crate) fn parse_human_size(raw: &str) -> u64 {
    let s = raw.trim().replace('\u{a0}', " ").replace(',', ".");
    let mut num_end = 0;
    for (idx, ch) in s.char_indices() {
        if ch.is_ascii_digit() || ch == '.' {
            num_end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    let val: f64 = s[..num_end].parse().unwrap_or(0.0);
    let unit = s[num_end..].trim().to_ascii_lowercase();
    let mult = if unit.starts_with("gi") {
        1024.0 * 1024.0 * 1024.0
    } else if unit.starts_with("gb") {
        1_000_000_000.0
    } else if unit.starts_with("mi") {
        1024.0 * 1024.0
    } else if unit.starts_with("mb") {
        1_000_000.0
    } else if unit.starts_with("ki") {
        1024.0
    } else if unit.starts_with("kb") {
        1_000.0
    } else {
        1.0
    };
    (val * mult).max(0.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list_columns_and_human_sizes() {
        let out = "org.mozilla.firefox\tFirefox\t135.0\tstable\tx86_64\tflathub\t245.5 MB\tabc123\tabc123\torg.freedesktop.Platform/x86_64/24.08\tcurrent\n";
        let rows = parse_list_columns(out, &SecondPackageScope::User, SecondPackageKind::App);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].native_id, "org.mozilla.firefox");
        assert_eq!(rows[0].name, "Firefox");
        assert_eq!(rows[0].origin, "flathub");
        assert!(rows[0].size_bytes > 240_000_000);
        assert_eq!(
            rows[0].runtime.as_deref(),
            Some("org.freedesktop.Platform/x86_64/24.08")
        );
    }
}
