//! Remote CRUD (`flatpak remotes`, `remote-add`, `remote-delete`, `remote-modify`)
//! and local `.flatpakref` / `.flatpak` / `.flatpakrepo` preview parsing (DOCS/FLATPAK.md 4.4, 4.9).

use super::catalog::invalidate_catalog_cache;
use super::cli::{
    run_query, spawn_transaction, validate_id, validate_local_file, validate_remote_name,
    validate_remote_url, FlatpakEnv, QUERY_TIMEOUT, REMOTE_QUERY_TIMEOUT,
};
use super::error::classify_cli_failure;
use super::metadata::parse_ini;
use std::fs;
use std::path::Path;
use tux_abi::package_engine::{OperationHandle, TxEmitter};
use tux_abi::second_package_manager::{
    SecondLocalFile, SecondLocalFileKind, SecondManagerError, SecondPackageScope, SecondRemote,
};

pub fn list_remotes(env: &FlatpakEnv) -> Result<Vec<SecondRemote>, SecondManagerError> {
    let mut all = Vec::new();
    let mut any_ok = false;
    let mut last_err = None;

    for scope in [SecondPackageScope::User, SecondPackageScope::System] {
        match list_remotes_in_scope(env, &scope) {
            Ok(mut r) => {
                any_ok = true;
                all.append(&mut r);
            }
            Err(e) => {
                if e == SecondManagerError::Unavailable {
                    return Err(e);
                }
                last_err = Some(e);
            }
        }
    }
    if any_ok {
        Ok(all)
    } else if let Some(err) = last_err {
        Err(err)
    } else {
        Ok(Vec::new())
    }
}

pub fn list_remotes_in_scope(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
) -> Result<Vec<SecondRemote>, SecondManagerError> {
    let args = vec![
        "remotes".into(),
        "-d".into(),
        "--show-disabled".into(),
        "--columns=name:f,title:f,url:f,options:f".into(),
    ];
    let cap = run_query(env, Some(scope), &args, QUERY_TIMEOUT)?;
    if cap.success() {
        return Ok(parse_remotes_columns(&cap.stdout, scope));
    }

    // Fallback for older flatpak versions without --columns
    let fallback_args = vec!["remotes".into(), "-d".into(), "--show-disabled".into()];
    let cap2 = run_query(env, Some(scope), &fallback_args, QUERY_TIMEOUT)?;
    if cap2.success() {
        return Ok(parse_remotes_fallback(&cap2.stdout, scope));
    }
    Err(classify_cli_failure(
        &cap2.stderr,
        cap2.code,
        cap2.timed_out,
        false,
    ))
}

/// Read live details for a single remote via `flatpak remote-info`.
pub fn remote_info_summary(
    env: &FlatpakEnv,
    scope: &SecondPackageScope,
    remote: &str,
) -> Result<String, SecondManagerError> {
    validate_remote_name(remote)?;
    let args = vec!["remote-info".into(), remote.into()];
    let cap = run_query(env, Some(scope), &args, REMOTE_QUERY_TIMEOUT)?;
    if cap.success() {
        Ok(cap.stdout)
    } else {
        Err(classify_cli_failure(
            &cap.stderr,
            cap.code,
            cap.timed_out,
            false,
        ))
    }
}

pub fn add_remote(
    env: FlatpakEnv,
    name: &str,
    url: &str,
    scope: SecondPackageScope,
    gpg_verify: bool,
    emit: TxEmitter,
) -> OperationHandle {
    if let Err(e) = validate_remote_name(name).and_then(|_| validate_remote_url(url)) {
        return error_handle(emit, e);
    }

    // Check duplicate name in that scope
    if let Ok(existing) = list_remotes_in_scope(&env, &scope) {
        if existing.iter().any(|r| r.name == name) {
            return error_handle(
                emit,
                SecondManagerError::InvalidInput {
                    detail: format!("Remote \"{name}\" already exists in {} scope.", scope.label()),
                },
            );
        }
    }

    let trimmed = url.trim();
    let is_flatpakrepo = trimmed.to_ascii_lowercase().ends_with(".flatpakrepo")
        && Path::new(trimmed).is_absolute();
    let mut args = vec!["remote-add".to_string(), "--if-not-exists".to_string()];
    if !gpg_verify {
        args.push("--no-gpg-verify".to_string());
    }
    if is_flatpakrepo {
        args.push("--from".to_string());
    }
    args.push(name.to_string());
    args.push(trimmed.to_string());

    let cache_root = env.cache_root.clone();
    spawn_transaction(
        env,
        scope,
        args,
        emit,
        Some(Box::new(move || invalidate_catalog_cache(&cache_root))),
    )
}

pub fn remove_remote(
    env: FlatpakEnv,
    name: &str,
    scope: SecondPackageScope,
    force: bool,
    emit: TxEmitter,
) -> OperationHandle {
    if let Err(e) = validate_remote_name(name) {
        return error_handle(emit, e);
    }
    let mut args = vec!["remote-delete".to_string()];
    if force {
        args.push("--force".to_string());
    }
    args.push(name.to_string());
    let cache_root = env.cache_root.clone();
    spawn_transaction(
        env,
        scope,
        args,
        emit,
        Some(Box::new(move || invalidate_catalog_cache(&cache_root))),
    )
}

pub fn modify_remote_url(
    env: FlatpakEnv,
    name: &str,
    new_url: &str,
    scope: SecondPackageScope,
    emit: TxEmitter,
) -> OperationHandle {
    if let Err(e) = validate_remote_name(name).and_then(|_| validate_remote_url(new_url)) {
        return error_handle(emit, e);
    }
    let args = vec![
        "remote-modify".to_string(),
        name.to_string(),
        format!("--url={}", new_url.trim()),
    ];
    let cache_root = env.cache_root.clone();
    spawn_transaction(
        env,
        scope,
        args,
        emit,
        Some(Box::new(move || invalidate_catalog_cache(&cache_root))),
    )
}

/// Change name, URL and/or GPG verification of one remote. Renaming runs a
/// small sequence: add the new name with the same settings, then delete the
/// old one.
pub fn modify_remote(
    env: FlatpakEnv,
    name: &str,
    new_name: &str,
    new_url: &str,
    scope: SecondPackageScope,
    gpg_verify: Option<bool>,
    emit: TxEmitter,
) -> OperationHandle {
    let new_name = new_name.trim();
    let new_name = if new_name.is_empty() { name } else { new_name };
    if let Err(e) = validate_remote_name(name).and_then(|_| validate_remote_name(new_name)) {
        return error_handle(emit, e);
    }
    let trimmed_url = new_url.trim();
    if !trimmed_url.is_empty() {
        if let Err(e) = validate_remote_url(trimmed_url) {
            return error_handle(emit, e);
        }
    }

    let cache_root = env.cache_root.clone();
    if new_name == name {
        let mut args = vec!["remote-modify".to_string(), name.to_string()];
        if !trimmed_url.is_empty() {
            args.push(format!("--url={trimmed_url}"));
        }
        match gpg_verify {
            Some(true) => args.push("--gpg-verify".to_string()),
            Some(false) => args.push("--no-gpg-verify".to_string()),
            None => {}
        }
        return spawn_transaction(
            env,
            scope,
            args,
            emit,
            Some(Box::new(move || invalidate_catalog_cache(&cache_root))),
        );
    }

    // Renaming: read the current remote so the new one keeps its URL/GPG.
    let current = match list_remotes_in_scope(&env, &scope) {
        Ok(list) => list.into_iter().find(|r| r.name == name),
        Err(e) => return error_handle(emit, e),
    };
    let Some(current) = current else {
        return error_handle(
            emit,
            SecondManagerError::RemoteNotFound {
                remote: name.to_string(),
            },
        );
    };
    let url = if trimmed_url.is_empty() {
        current.url.clone()
    } else {
        trimmed_url.to_string()
    };
    let gpg = gpg_verify.unwrap_or(current.gpg_verify);

    let mut add_args = vec!["remote-add".to_string(), "--if-not-exists".to_string()];
    if !gpg {
        add_args.push("--no-gpg-verify".to_string());
    }
    add_args.push(new_name.to_string());
    add_args.push(url);

    let mut gpg_args = vec!["remote-modify".to_string(), new_name.to_string()];
    match gpg_verify {
        Some(true) => gpg_args.push("--gpg-verify".to_string()),
        Some(false) => gpg_args.push("--no-gpg-verify".to_string()),
        None => {}
    }

    let delete_args = vec![
        "remote-delete".to_string(),
        "--force".to_string(),
        name.to_string(),
    ];
    let mut steps = vec![add_args];
    if gpg_verify.is_some() {
        steps.push(gpg_args);
    }
    steps.push(delete_args);
    spawn_sequence(env, scope, steps, emit)
}

fn spawn_sequence(
    env: FlatpakEnv,
    scope: SecondPackageScope,
    steps: Vec<Vec<String>>,
    emit: TxEmitter,
) -> OperationHandle {
    let err_slot: std::sync::Arc<std::sync::Mutex<Option<SecondManagerError>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let slot = err_slot.clone();
    let cache_root = env.cache_root.clone();
    let join = std::thread::spawn(move || {
        for args in steps {
            let h = spawn_transaction(env.clone(), scope.clone(), args, emit.clone(), None);
            let (code, err) = h.wait_result();
            if code != 0 {
                *tux_abi::sync::lock(&slot) = Some(err.unwrap_or_else(|| {
                    SecondManagerError::CommandFailed {
                        detail: "remote-modify failed".into(),
                    }
                }));
                return code;
            }
        }
        invalidate_catalog_cache(&cache_root);
        0
    });
    let mut handle = OperationHandle::spawned(join);
    handle.attach_second_error(err_slot);
    handle
}

/// Preview a local `.flatpakref`, `.flatpak`, or `.flatpakrepo` file without mutating state.
pub fn preview_local_file(path: &Path) -> SecondLocalFile {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let kind = if lower.ends_with(".flatpakref") {
        SecondLocalFileKind::FlatpakRef
    } else if lower.ends_with(".flatpakrepo") {
        SecondLocalFileKind::FlatpakRepo
    } else if lower.ends_with(".flatpak") {
        SecondLocalFileKind::Bundle
    } else {
        return SecondLocalFile {
            path: path.to_path_buf(),
            validation_error: Some(
                "Unsupported file type. Expected .flatpakref, .flatpak, or .flatpakrepo.".into(),
            ),
            ..Default::default()
        };
    };

    let canonical = match validate_local_file(path, &[".flatpakref", ".flatpak", ".flatpakrepo"]) {
        Ok(p) => p,
        Err(e) => {
            return SecondLocalFile {
                path: path.to_path_buf(),
                kind,
                validation_error: Some(e.user_message()),
                ..Default::default()
            };
        }
    };

    if kind == SecondLocalFileKind::Bundle {
        let title = canonical
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string);
        return SecondLocalFile {
            path: canonical,
            kind,
            title,
            ..Default::default()
        };
    }

    let meta = match fs::metadata(&canonical) {
        Ok(m) if m.len() <= 512 * 1024 => m,
        Ok(_) => {
            return SecondLocalFile {
                path: canonical,
                kind,
                validation_error: Some("Local Flatpak file is unexpectedly large.".into()),
                ..Default::default()
            };
        }
        Err(e) => {
            return SecondLocalFile {
                path: canonical,
                kind,
                validation_error: Some(e.to_string()),
                ..Default::default()
            };
        }
    };
    let _ = meta;

    let text = match fs::read_to_string(&canonical) {
        Ok(t) => t,
        Err(e) => {
            return SecondLocalFile {
                path: canonical,
                kind,
                validation_error: Some(format!("Cannot read file: {e}")),
                ..Default::default()
            };
        }
    };

    parse_flatpak_ini_preview(canonical, kind, &text)
}

pub fn parse_flatpak_ini_preview(
    path: std::path::PathBuf,
    kind: SecondLocalFileKind,
    text: &str,
) -> SecondLocalFile {
    let parsed = parse_ini(text);
    let sec = match kind {
        SecondLocalFileKind::FlatpakRef => "Flatpak Ref",
        SecondLocalFileKind::FlatpakRepo => "Flatpak Repo",
        SecondLocalFileKind::Bundle => return SecondLocalFile { path, kind, ..Default::default() },
    };

    let name = parsed.get(sec, "Name").map(str::to_string);
    let title = parsed.get(sec, "Title").map(str::to_string);
    let url = parsed.get(sec, "Url").map(str::to_string);
    let runtime_repo = parsed.get(sec, "RuntimeRepo").map(str::to_string);
    let is_runtime = parsed
        .get(sec, "IsRuntime")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let branch = parsed
        .get(sec, "Branch")
        .or_else(|| parsed.get(sec, "DefaultBranch"))
        .map(str::to_string);
    let has_gpg_key = parsed
        .get(sec, "GPGKey")
        .is_some_and(|v| !v.trim().is_empty());

    let mut validation_error = None;
    if kind == SecondLocalFileKind::FlatpakRef {
        if let Some(ref n) = name {
            if let Err(e) = validate_id(n) {
                validation_error = Some(e.user_message());
            }
        } else {
            validation_error = Some("Missing Name field in .flatpakref file.".into());
        }
    }
    if validation_error.is_none() {
        match url.as_deref() {
            Some(u) if !u.trim().is_empty() => {
                if !u.trim().starts_with("https://") {
                    validation_error =
                        Some("Only https:// remote URLs are allowed in Flatpak files.".into());
                }
            }
            _ => {
                validation_error = Some("Missing Url field in Flatpak file.".into());
            }
        }
    }

    SecondLocalFile {
        path,
        kind,
        name,
        title,
        url,
        runtime_repo,
        is_runtime,
        branch,
        arch: None,
        has_gpg_key,
        validation_error,
    }
}

pub(crate) fn parse_remotes_columns(stdout: &str, scope: &SecondPackageScope) -> Vec<SecondRemote> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.is_empty() {
            continue;
        }
        let name = cols[0].trim();
        if name.is_empty() || name.eq_ignore_ascii_case("Name") {
            continue;
        }
        let title = cols.get(1).map(|s| s.trim()).unwrap_or("");
        let url = cols.get(2).map(|s| s.trim()).unwrap_or("");
        let opts_raw = cols.get(3).map(|s| s.trim()).unwrap_or("");
        let options: Vec<String> = opts_raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "-")
            .map(String::from)
            .collect();
        let disabled = options.iter().any(|o| o == "disabled");
        let gpg_verify = !options
            .iter()
            .any(|o| o == "no-gpg-verify" || o == "gpg-verify=false");
        out.push(SecondRemote {
            name: name.to_string(),
            title: if title.is_empty() || title == "-" {
                name.to_string()
            } else {
                title.to_string()
            },
            url: if url == "-" { String::new() } else { url.to_string() },
            scope: scope.clone(),
            gpg_verify,
            disabled,
            options,
        });
    }
    out
}

pub(crate) fn parse_remotes_fallback(stdout: &str, scope: &SecondPackageScope) -> Vec<SecondRemote> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Name") {
            continue;
        }
        let parts: Vec<&str> = if line.contains('\t') {
            line.split('\t').map(str::trim).collect()
        } else {
            trimmed.split_whitespace().collect()
        };
        let Some(name) = parts.first().copied().filter(|s| !s.is_empty()) else {
            continue;
        };
        let url = parts
            .iter()
            .find(|p| p.starts_with("http://") || p.starts_with("https://") || p.starts_with("file://"))
            .copied()
            .unwrap_or("");
        let opts_str = parts.last().copied().unwrap_or("");
        let options: Vec<String> = opts_str
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "-")
            .map(String::from)
            .collect();
        let disabled = line.contains("disabled");
        let gpg_verify = !line.contains("no-gpg-verify");
        out.push(SecondRemote {
            name: name.to_string(),
            title: name.to_string(),
            url: url.to_string(),
            scope: scope.clone(),
            gpg_verify,
            disabled,
            options,
        });
    }
    out
}

fn error_handle(emit: TxEmitter, err: SecondManagerError) -> OperationHandle {
    tux_abi::package_engine::emit_output(&emit, format!("{}\n", err.user_message()));
    let mut handle = OperationHandle::finished(-1);
    handle.set_second_error(err);
    handle
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_remotes_columns_and_fallback() {
        let out = "flathub\tFlathub\thttps://dl.flathub.org/repo/\tuser\n\
                   test-repo\t-\thttps://example.org/repo\tdisabled,no-gpg-verify\n";
        let r = parse_remotes_columns(out, &SecondPackageScope::User);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].name, "flathub");
        assert_eq!(r[0].title, "Flathub");
        assert!(r[0].gpg_verify);
        assert!(!r[0].disabled);
        assert_eq!(r[1].name, "test-repo");
        assert!(!r[1].gpg_verify);
        assert!(r[1].disabled);
    }

    #[test]
    fn parses_flatpakref_and_flatpakrepo_previews() {
        let ref_ini = "[Flatpak Ref]\nName=org.mozilla.firefox\nTitle=Firefox\nUrl=https://dl.flathub.org/repo/appstream/org.mozilla.firefox.flatpakref\nRuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo\nGPGKey=ABC123\n";
        let p = parse_flatpak_ini_preview(
            PathBuf::from("/tmp/firefox.flatpakref"),
            SecondLocalFileKind::FlatpakRef,
            ref_ini,
        );
        assert!(p.validation_error.is_none());
        assert_eq!(p.name.as_deref(), Some("org.mozilla.firefox"));
        assert_eq!(p.title.as_deref(), Some("Firefox"));
        assert!(p.has_gpg_key);

        let bad_ref = "[Flatpak Ref]\nName=-rf\nUrl=http://evil.example/repo\n";
        let bp = parse_flatpak_ini_preview(
            PathBuf::from("/tmp/bad.flatpakref"),
            SecondLocalFileKind::FlatpakRef,
            bad_ref,
        );
        assert!(bp.validation_error.is_some());
    }
}
