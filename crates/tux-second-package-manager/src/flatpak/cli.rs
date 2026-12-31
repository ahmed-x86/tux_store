//! Process runner, argument validation, `pkexec` elevation, timeouts,
//! cancellation, and progress parsing for the `flatpak` CLI.

use super::error::classify_cli_failure;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tux_abi::package_engine::{emit_output, emit_progress, OperationHandle, TxEmitter};
use tux_abi::paths;
use tux_abi::second_package_manager::{SecondManagerError, SecondPackageScope};
use tux_abi::stream::{LineSplitter, Utf8Stream};

pub(crate) const QUERY_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const REMOTE_QUERY_TIMEOUT: Duration = Duration::from_secs(20);

/// Injectable paths & overrides so all CLI behavior is testable with fake binaries.
#[derive(Debug, Clone)]
pub struct FlatpakEnv {
    pub flatpak_bin: PathBuf,
    pub pkexec_bin: PathBuf,
    pub system_root: PathBuf,
    pub user_root: PathBuf,
    pub cache_root: PathBuf,
    pub is_root_override: Option<bool>,
}

impl Default for FlatpakEnv {
    fn default() -> Self {
        let user_root = std::env::var_os("FLATPAK_USER_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let data = std::env::var_os("XDG_DATA_HOME")
                    .filter(|d| !d.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| paths::home().join(".local/share"));
                data.join("flatpak")
            });
        let system_root = std::env::var_os("FLATPAK_SYSTEM_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/lib/flatpak"));
        let flatpak_bin = paths::find_in_path("flatpak")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("flatpak"));
        let pkexec_bin = paths::find_in_path("pkexec")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("pkexec"));
        Self {
            flatpak_bin,
            pkexec_bin,
            system_root,
            user_root,
            cache_root: paths::cache_dir().join("flatpak"),
            is_root_override: None,
        }
    }
}

impl FlatpakEnv {
    pub fn is_root(&self) -> bool {
        self.is_root_override
            .unwrap_or_else(|| unsafe { libc::geteuid() == 0 })
    }

    pub fn root_for_scope(&self, scope: &SecondPackageScope) -> PathBuf {
        match scope {
            SecondPackageScope::User => self.user_root.clone(),
            SecondPackageScope::System => self.system_root.clone(),
            SecondPackageScope::Installation(name) => self.system_root.join(name),
        }
    }
}

// ───────────────────────────── validation ─────────────────────────────

pub(crate) fn validate_id(id: &str) -> Result<(), SecondManagerError> {
    if id.is_empty() || id.len() > 255 {
        return Err(SecondManagerError::InvalidInput {
            detail: "application/runtime id must be 1..=255 characters".into(),
        });
    }
    if id.starts_with('-') || id.starts_with('.') || id.contains("..") {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid Flatpak id {id:?}"),
        });
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid characters in Flatpak id {id:?}"),
        });
    }
    Ok(())
}

pub(crate) fn validate_ref_or_id(r: &str) -> Result<(), SecondManagerError> {
    if r.is_empty() || r.len() > 320 || r.starts_with('-') || r.contains("..") {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid Flatpak ref {r:?}"),
        });
    }
    if !r
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
    {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid characters in Flatpak ref {r:?}"),
        });
    }
    Ok(())
}

pub(crate) fn validate_remote_name(name: &str) -> Result<(), SecondManagerError> {
    if name.is_empty() || name.len() > 128 || name.starts_with('-') || name.starts_with('.') {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid remote name {name:?}"),
        });
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid characters in remote name {name:?}"),
        });
    }
    Ok(())
}

pub(crate) fn validate_branch(branch: &str) -> Result<(), SecondManagerError> {
    if branch.is_empty() || branch.len() > 128 || branch.starts_with('-') || branch.contains("..") {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid branch {branch:?}"),
        });
    }
    if !branch
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
    {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid branch {branch:?}"),
        });
    }
    Ok(())
}

pub(crate) fn validate_arch(arch: &str) -> Result<(), SecondManagerError> {
    if arch.is_empty() || arch.len() > 64 || arch.starts_with('-') {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid architecture {arch:?}"),
        });
    }
    if !arch
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("invalid architecture {arch:?}"),
        });
    }
    Ok(())
}

pub(crate) fn validate_remote_url(url: &str) -> Result<(), SecondManagerError> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 512
        || trimmed.starts_with('-')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(SecondManagerError::InvalidInput {
            detail: "remote URL must not be empty or contain whitespace/control characters".into(),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.is_empty() || host.contains('@') {
            return Err(SecondManagerError::InvalidInput {
                detail: "invalid https remote URL".into(),
            });
        }
        return Ok(());
    }
    if let Some(path) = trimmed.strip_prefix("file://") {
        let p = Path::new(path);
        if !p.is_absolute() || path.contains("..") {
            return Err(SecondManagerError::InvalidInput {
                detail: "file:// URL must be an absolute path without '..'".into(),
            });
        }
        return Ok(());
    }
    // Local .flatpakrepo file path is also accepted by flatpak remote-add --from
    let p = Path::new(trimmed);
    if p.is_absolute()
        && trimmed.ends_with(".flatpakrepo")
        && !trimmed.contains("..")
        && p.is_file()
    {
        return Ok(());
    }
    Err(SecondManagerError::InvalidInput {
        detail: "remote URL must start with https:// or point to a local .flatpakrepo file".into(),
    })
}

pub(crate) fn validate_local_file(
    path: &Path,
    allowed_exts: &[&str],
) -> Result<PathBuf, SecondManagerError> {
    let raw = path.to_string_lossy();
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err(SecondManagerError::InvalidInput {
            detail: "invalid local file path".into(),
        });
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| SecondManagerError::InvalidInput {
            detail: "local file path has no file name".into(),
        })?;
    if file_name.starts_with('-') {
        return Err(SecondManagerError::InvalidInput {
            detail: "local file name must not start with '-'".into(),
        });
    }
    let lower = file_name.to_ascii_lowercase();
    if !allowed_exts.iter().any(|ext| lower.ends_with(ext)) {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("unsupported file extension for {file_name}"),
        });
    }
    let canonical = std::fs::canonicalize(path).map_err(|e| SecondManagerError::NotFound {
        detail: format!("{}: {e}", path.display()),
    })?;
    if !canonical.is_file() {
        return Err(SecondManagerError::InvalidInput {
            detail: format!("{} is not a regular file", canonical.display()),
        });
    }
    Ok(canonical)
}

pub(crate) fn scope_flag(scope: &SecondPackageScope) -> Result<String, SecondManagerError> {
    match scope {
        SecondPackageScope::User => Ok("--user".into()),
        SecondPackageScope::System => Ok("--system".into()),
        SecondPackageScope::Installation(name) => {
            validate_remote_name(name)?;
            Ok(format!("--installation={name}"))
        }
    }
}

pub(crate) fn needs_elevation(env: &FlatpakEnv, scope: &SecondPackageScope) -> bool {
    !env.is_root()
        && matches!(
            scope,
            SecondPackageScope::System | SecondPackageScope::Installation(_)
        )
}

/// Build `(program, argv)` with explicit argv and NO shell.
pub(crate) fn build_command_spec(
    env: &FlatpakEnv,
    scope: Option<&SecondPackageScope>,
    mut flatpak_args: Vec<String>,
    elevate: bool,
) -> Result<(String, Vec<String>), SecondManagerError> {
    if let Some(sc) = scope {
        let flag = scope_flag(sc)?;
        if !flatpak_args.iter().any(|a| a == &flag) {
            flatpak_args.insert(1.min(flatpak_args.len()), flag);
        }
    }
    let flatpak_str = env.flatpak_bin.to_string_lossy().into_owned();
    if elevate && scope.is_some_and(|sc| needs_elevation(env, sc)) {
        let mut argv = vec![
            "env".to_string(),
            "LC_ALL=C".to_string(),
            "LANG=C".to_string(),
            flatpak_str,
        ];
        argv.extend(flatpak_args);
        Ok((env.pkexec_bin.to_string_lossy().into_owned(), argv))
    } else {
        Ok((flatpak_str, flatpak_args))
    }
}

// ───────────────────────────── read-only runner ─────────────────────────────

#[derive(Debug, Default, Clone)]
pub(crate) struct Captured {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
    pub timed_out: bool,
}

impl Captured {
    pub fn success(&self) -> bool {
        self.code == Some(0) && !self.timed_out
    }
}

/// Run a read-only `flatpak` command with timeout (never uses elevation or shell).
pub(crate) fn run_query(
    env: &FlatpakEnv,
    scope: Option<&SecondPackageScope>,
    args: &[String],
    timeout: Duration,
) -> Result<Captured, SecondManagerError> {
    let (program, argv) = build_command_spec(env, scope, args.to_vec(), false)?;
    log::trace!(target: "tux-flatpak", "query: {program} {argv:?}");

    let mut child = Command::new(&program)
        .args(&argv)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                SecondManagerError::Unavailable
            } else {
                SecondManagerError::CommandFailed {
                    detail: format!("failed to start {program}: {e}"),
                }
            }
        })?;

    let out_h = drain_bytes(child.stdout.take());
    let err_h = drain_bytes(child.stderr.take());

    let deadline = Instant::now() + timeout;
    let mut nap = 2u64;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    break child.wait().ok();
                }
                thread::sleep(Duration::from_millis(nap));
                nap = (nap * 2).min(25);
            }
            Err(_) => break None,
        }
    };

    let stdout = out_h.join().unwrap_or_default();
    let stderr = err_h.join().unwrap_or_default();
    Ok(Captured {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        code: status.and_then(|s| s.code()),
        timed_out,
    })
}

fn drain_bytes<R: Read + Send + 'static>(reader: Option<R>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = reader {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    })
}

// ───────────────────────── transaction runner ─────────────────────────

/// Spawn a cancellable mutating `flatpak` transaction in its own process group.
pub(crate) fn spawn_transaction(
    env: FlatpakEnv,
    scope: SecondPackageScope,
    args: Vec<String>,
    emit: TxEmitter,
    on_success: Option<Box<dyn FnOnce() + Send>>,
) -> OperationHandle {
    let spec = match build_command_spec(&env, Some(&scope), args, true) {
        Ok(s) => s,
        Err(err) => {
            emit_output(&emit, format!("{}\n", err.user_message()));
            let mut handle = OperationHandle::finished(-1);
            handle.set_second_error(err);
            return handle;
        }
    };
    let (program, argv) = spec;

    let cancelled = Arc::new(AtomicBool::new(false));
    let pid_slot = Arc::new(AtomicI32::new(0));
    let err_slot: Arc<Mutex<Option<SecondManagerError>>> = Arc::new(Mutex::new(None));

    let cancel_flag = cancelled.clone();
    let cancel_pid = pid_slot.clone();
    let cancel_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        cancel_flag.store(true, Ordering::SeqCst);
        let pid = cancel_pid.load(Ordering::SeqCst);
        if pid > 0 {
            // Terminate the entire process group (terminates child + pkexec wrappers/helpers).
            unsafe {
                let rc = libc::kill(-pid, libc::SIGTERM);
                if rc != 0 {
                    let _ = libc::kill(pid, libc::SIGTERM);
                }
            }
            for _ in 0..15 {
                if cancel_pid.load(Ordering::SeqCst) == 0 {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            let pid = cancel_pid.load(Ordering::SeqCst);
            if pid > 0 {
                unsafe {
                    let rc = libc::kill(-pid, libc::SIGKILL);
                    if rc != 0 {
                        let _ = libc::kill(pid, libc::SIGKILL);
                    }
                }
            }
        }
    });

    let thread_err_slot = err_slot.clone();
    let join = thread::spawn(move || {
        log::info!(target: "tux-flatpak", "starting transaction: {program} {argv:?}");
        if cancelled.load(Ordering::SeqCst) {
            emit_output(&emit, "Cancelled\n");
            *tux_abi::sync::lock(&thread_err_slot) = Some(SecondManagerError::Cancelled);
            return 130;
        }

        let mut cmd = Command::new(&program);
        cmd.args(&argv)
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Own process group so cancellation terminates children cleanly.
        cmd.process_group(0);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let err = if e.kind() == std::io::ErrorKind::NotFound {
                    SecondManagerError::Unavailable
                } else {
                    SecondManagerError::CommandFailed {
                        detail: format!("failed to start {program}: {e}"),
                    }
                };
                emit_output(&emit, format!("{}\n", err.user_message()));
                *tux_abi::sync::lock(&thread_err_slot) = Some(err);
                return -1;
            }
        };

        let raw_pid = child.id() as i32;
        pid_slot.store(raw_pid, Ordering::SeqCst);
        if cancelled.load(Ordering::SeqCst) {
            unsafe {
                let _ = libc::kill(-raw_pid, libc::SIGTERM);
            }
        }

        let stderr_tail = Arc::new(Mutex::new(String::new()));
        let out_h = child.stdout.take().map(|s| {
            let emit = emit.clone();
            thread::spawn(move || pump_stream(s, emit, None))
        });
        let err_h = child.stderr.take().map(|s| {
            let emit = emit.clone();
            let tail = stderr_tail.clone();
            thread::spawn(move || pump_stream(s, emit, Some(tail)))
        });

        let status = child.wait().ok();
        pid_slot.store(0, Ordering::SeqCst);

        for h in [out_h, err_h].into_iter().flatten() {
            let _ = h.join();
        }

        if cancelled.load(Ordering::SeqCst) {
            emit_output(&emit, "Cancelled\n");
            *tux_abi::sync::lock(&thread_err_slot) = Some(SecondManagerError::Cancelled);
            return 130;
        }

        let code = status.and_then(|s| s.code()).unwrap_or(-1);
        if code == 0 {
            if let Some(cb) = on_success {
                cb();
            }
            return 0;
        }

        let tail = tux_abi::sync::lock(&stderr_tail).clone();
        let err = classify_cli_failure(&tail, Some(code), false, false);
        log::warn!(target: "tux-flatpak", "flatpak transaction failed (code={code}): {tail}");
        *tux_abi::sync::lock(&thread_err_slot) = Some(err);
        code
    });

    let mut handle = OperationHandle::cancellable(join, cancel_fn);
    handle.attach_second_error(err_slot);
    handle
}

fn pump_stream<R: Read>(
    mut reader: R,
    emit: TxEmitter,
    capture_tail: Option<Arc<Mutex<String>>>,
) {
    let mut buf = [0u8; 4096];
    let mut utf8 = Utf8Stream::default();
    let mut splitter = LineSplitter::default();
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let text = utf8.push(&buf[..n]);
        if text.is_empty() {
            continue;
        }
        if let Some(cap) = &capture_tail {
            let mut g = tux_abi::sync::lock(cap);
            g.push_str(&text);
            if g.len() > 8192 {
                let drop_at = g.len() - 4096;
                let mut idx = drop_at;
                while !g.is_char_boundary(idx) && idx < g.len() {
                    idx += 1;
                }
                g.drain(..idx);
            }
        }
        for line in splitter.push(&text) {
            if let Some(frac) = parse_progress_line(&line) {
                emit_progress(&emit, frac);
            }
        }
        emit_output(&emit, text);
    }
}

/// Extract a `0.0..=1.0` progress fraction from a line of `flatpak` output.
pub(crate) fn parse_progress_line(line: &str) -> Option<f64> {
    // Look for `<num>%` (e.g. "Installing 1/3 ... 45%")
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut last_pct: Option<f64> = None;
    while i < bytes.len() {
        if bytes[i] == b'%' && i > 0 {
            let mut start = i;
            while start > 0 && bytes[start - 1].is_ascii_digit() {
                start -= 1;
            }
            if start < i {
                if let Ok(num) = line[start..i].parse::<f64>() {
                    if (0.0..=100.0).contains(&num) {
                        last_pct = Some((num / 100.0).clamp(0.0, 1.0));
                    }
                }
            }
        }
        i += 1;
    }
    if last_pct.is_some() {
        return last_pct;
    }

    // Fallback: step indicator like "[2/4]" or "2/4" when paired with action verbs
    let lower = line.to_ascii_lowercase();
    if lower.contains("install") || lower.contains("updat") || lower.contains("uninstall") {
        for word in line.split_whitespace() {
            let clean = word.trim_matches(|c: char| !c.is_ascii_digit() && c != '/');
            if let Some((a, b)) = clean.split_once('/') {
                if let (Ok(cur), Ok(tot)) = (a.parse::<f64>(), b.parse::<f64>()) {
                    if tot > 0.0 && cur <= tot {
                        return Some((cur / tot).clamp(0.0, 1.0));
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ids_and_rejects_option_injection() {
        assert!(validate_id("org.mozilla.firefox").is_ok());
        assert!(validate_id("org.gnome.Platform").is_ok());
        assert!(validate_id("-rf").is_err());
        assert!(validate_id("--system").is_err());
        assert!(validate_id("org.bad id").is_err());
        assert!(validate_id("../etc").is_err());

        assert!(validate_remote_name("flathub").is_ok());
        assert!(validate_remote_name("flathub-beta").is_ok());
        assert!(validate_remote_name("-bad").is_err());

        assert!(validate_remote_url("https://dl.flathub.org/repo/flathub.flatpakrepo").is_ok());
        assert!(validate_remote_url("http://insecure.example/repo").is_err());
        assert!(validate_remote_url("--help").is_err());
    }

    #[test]
    fn command_spec_elevates_only_system_scope_when_non_root() {
        let env = FlatpakEnv {
            flatpak_bin: PathBuf::from("/usr/bin/flatpak"),
            pkexec_bin: PathBuf::from("/usr/bin/pkexec"),
            is_root_override: Some(false),
            ..Default::default()
        };

        let (prog, argv) = build_command_spec(
            &env,
            Some(&SecondPackageScope::User),
            vec!["install".into(), "flathub".into(), "org.mozilla.firefox".into()],
            true,
        )
        .unwrap();
        assert_eq!(prog, "/usr/bin/flatpak");
        assert_eq!(argv, ["install", "--user", "flathub", "org.mozilla.firefox"]);

        let (prog, argv) = build_command_spec(
            &env,
            Some(&SecondPackageScope::System),
            vec!["install".into(), "flathub".into(), "org.mozilla.firefox".into()],
            true,
        )
        .unwrap();
        assert_eq!(prog, "/usr/bin/pkexec");
        assert_eq!(
            argv,
            [
                "env",
                "LC_ALL=C",
                "LANG=C",
                "/usr/bin/flatpak",
                "install",
                "--system",
                "flathub",
                "org.mozilla.firefox"
            ]
        );
        // Never a shell
        assert!(!argv.iter().any(|a| a == "sh" || a == "bash"));
    }

    #[test]
    fn parses_progress_percentages_and_steps() {
        assert_eq!(parse_progress_line("Downloading... 42%"), Some(0.42));
        assert_eq!(parse_progress_line("[####      ] 100%"), Some(1.0));
        assert_eq!(parse_progress_line("Installing 1/4"), Some(0.25));
        assert_eq!(parse_progress_line("Nothing to do"), None);
    }

    #[test]
    fn cancellation_kills_and_reaps_child() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("tux-fp-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-flatpak");
        std::fs::write(&script, "#!/bin/sh\necho 'Starting... 10%'\nsleep 30\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let env = FlatpakEnv {
            flatpak_bin: script,
            is_root_override: Some(false),
            ..Default::default()
        };
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let emit: TxEmitter = Arc::new(move |ev| {
            if let tux_abi::package_engine::TxEvent::Output(s) = ev {
                tux_abi::sync::lock(&sink).push(s);
            }
        });
        let handle = spawn_transaction(
            env,
            SecondPackageScope::User,
            vec!["install".into()],
            emit,
            None,
        );
        thread::sleep(Duration::from_millis(120));
        handle.cancel();
        let (code, err) = handle.wait_result();
        assert_ne!(code, 0);
        assert_eq!(err, Some(SecondManagerError::Cancelled));
        let out = tux_abi::sync::lock(&events).join("");
        assert!(out.contains("Cancelled"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
