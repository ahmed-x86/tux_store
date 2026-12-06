//! Privileged dnf/rpm transactions through the same pty pipeline pacman/apt
//! use: `script -qec "env LC_ALL=C …" /dev/null`, wrapped in `pkexec` when
//! the process is not root.
//!
//! dnf's remove flags do not line up one-for-one with pacman's five modes, so
//! `remove_script()` composes the commands exactly as `pacman_to_dnf.md`'s
//! remove-mode table specifies:
//!
//! | Mode | Composition |
//! |---|---|
//! | Basic | `dnf remove -y -- pkg` |
//! | Reset | remove + `rm -f` the `%config` files rpm listed before removal |
//! | Clean | remove + `dnf autoremove -y` |
//! | Force | `dnf remove -y --skip-broken -- pkg` **or** `rpm -e --nodeps -- pkg` |
//! | Complete | remove + autoremove + config cleanup |

use crate::progress::{Kind, ProgressTracker};
use crate::runner::{run_rpm, T_INFO};
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tux_abi::stream::{LineSplitter, Utf8Stream};
use tux_abi::sync::lock;
use tux_abi::text::{is_valid_package_name, shell_quote};
use tux_abi::{Operation, RemoveMode};

#[derive(Debug, Clone)]
pub enum TxEvent {
    Output(String),
    Progress(f64),
}

/// `%config` files rpm still lists for an installed package. Called *before*
/// the removal so Reset/Complete can delete them afterwards.
pub fn config_files(name: &str) -> Vec<String> {
    if !is_valid_package_name(name) {
        return Vec::new();
    }
    let out = run_rpm(&["-q", "--configfiles", name], T_INFO);
    out.stdout
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('/') && !l.chars().any(char::is_control))
        .map(String::from)
        .collect()
}

/// The inner shell script for one removal mode. Public so the command
/// composition is unit-testable without touching the system.
pub fn remove_script(mode: RemoveMode, name: &str, config_files: &[String]) -> String {
    let pkg = shell_quote(name);
    let remove = format!("dnf remove -y -- {pkg}");
    let files = config_files
        .iter()
        .map(|f| shell_quote(f))
        .collect::<Vec<_>>()
        .join(" ");
    // No config files means no cleanup step at all: `rm -f --` with no operand
    // is an error on GNU rm and would turn a successful removal into a failure.
    let rm = (!files.is_empty()).then(|| format!("rm -f -- {files}"));
    match mode {
        RemoveMode::Basic => remove,
        // rpm keeps %config(noreplace) files on removal; -Rn drops them.
        RemoveMode::Reset => match rm {
            Some(rm) => format!("{remove} && {rm}"),
            None => remove,
        },
        RemoveMode::Clean => format!("{remove} && dnf autoremove -y"),
        // dnf has no exact dependency-ignore switch; try it first and fall
        // back to the raw rpm erasure, which is the "force" path.
        RemoveMode::Force => {
            format!("dnf remove -y --skip-broken -- {pkg} || rpm -e --nodeps -- {pkg}")
        }
        RemoveMode::Complete => match rm {
            Some(rm) => format!("{remove} && dnf autoremove -y && {rm}"),
            None => format!("{remove} && dnf autoremove -y"),
        },
    }
}

/// Map one `Operation` to `(program, full argv including `env LC_ALL=C`,
/// progress kind)`. Config files are only needed by Reset/Complete.
pub fn command_for(op: &Operation, config_files: &[String]) -> (&'static str, Vec<String>, Kind) {
    let common = ["env", "LC_ALL=C", "LANG=C"];
    let (program, args, kind) = match op {
        Operation::Install { name } => (
            "dnf",
            vec!["install".into(), "-y".into(), "--".into(), name.clone()],
            Kind::Install,
        ),
        Operation::Remove { name, mode } => (
            "sh",
            vec!["-c".into(), remove_script(*mode, name, config_files)],
            Kind::Remove,
        ),
        Operation::SystemUpgrade => (
            "dnf",
            vec!["upgrade".into(), "--refresh".into(), "-y".into()],
            Kind::Upgrade,
        ),
        Operation::SystemDowngrade => (
            "dnf",
            vec!["distro-sync".into(), "-y".into()],
            Kind::Upgrade,
        ),
        Operation::Downgrade { packages } => (
            "dnf",
            {
                let mut a: Vec<String> = vec!["downgrade".into(), "-y".into(), "--".into()];
                a.extend(packages.iter().cloned());
                a
            },
            Kind::Upgrade,
        ),
        Operation::InstallFile { path } => (
            "dnf",
            vec!["install".into(), "-y".into(), "--".into(), path.clone()],
            Kind::Install,
        ),
    };
    let mut full: Vec<String> = common.iter().map(|s| s.to_string()).collect();
    full.push(program.to_string());
    full.extend(args);
    (program, full, kind)
}

pub fn run_transaction(
    op: &Operation,
    weights: &HashMap<String, u64>,
    emit: Arc<dyn Fn(TxEvent) + Send + Sync>,
) -> i32 {
    // Config files must be read while the package is still installed.
    let configs = match op {
        Operation::Remove {
            name,
            mode: RemoveMode::Reset | RemoveMode::Complete,
        } => config_files(name),
        _ => Vec::new(),
    };
    let (_, argv, kind) = command_for(op, &configs);
    let is_root = unsafe { libc::geteuid() } == 0;
    let (program, args): (String, Vec<String>) =
        if let Some(script_bin) = tux_abi::paths::find_script_binary() {
            let inner = argv
                .iter()
                .map(|a| shell_quote(a))
                .collect::<Vec<_>>()
                .join(" ");
            if is_root {
                (
                    script_bin,
                    vec!["-qec".to_string(), inner, "/dev/null".to_string()],
                )
            } else {
                (
                    "pkexec".to_string(),
                    vec![
                        script_bin,
                        "-qec".to_string(),
                        inner,
                        "/dev/null".to_string(),
                    ],
                )
            }
        } else if is_root {
            let (first, rest) = argv.split_first().map_or(("env", &[][..]), |(f, r)| (f.as_str(), r));
            (first.to_string(), rest.to_vec())
        } else {
            ("pkexec".to_string(), argv)
        };
    log::info!("starting dnf transaction: {program} …");
    let mut child = match Command::new(&program)
        .args(&args)
        .stdin(Stdio::piped()) // kept open so `script` never sees EOF
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            emit(TxEvent::Output(format!("failed to start {program}: {e}\n")));
            return -1;
        }
    };
    let _stdin_guard = child.stdin.take();
    let tracker = Arc::new(Mutex::new(ProgressTracker::new(kind, weights.clone())));
    let out = child.stdout.take().map(|p| {
        let (e, t) = (emit.clone(), tracker.clone());
        std::thread::spawn(move || pump(p, e.as_ref(), Some(t)))
    });
    let err = child.stderr.take().map(|p| {
        let e = emit.clone();
        std::thread::spawn(move || pump(p, e.as_ref(), None))
    });
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    if let Some(h) = out {
        let _ = h.join();
    }
    if let Some(h) = err {
        let _ = h.join();
    }
    code
}

pub(crate) fn pump<R: Read, F: Fn(TxEvent) + Sync + ?Sized>(
    mut reader: R,
    emit: &F,
    tracker: Option<Arc<Mutex<ProgressTracker>>>,
) {
    let mut buf = [0u8; 8192];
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
        if let Some(t) = &tracker {
            for line in splitter.push(&text) {
                if let Some(v) = lock(t).feed_line(&line) {
                    emit(TxEvent::Progress(v));
                }
            }
        }
        emit(TxEvent::Output(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Vec<String> {
        vec!["/etc/foo.conf".into(), "/etc/bar baz.conf".into()]
    }

    #[test]
    fn basic_remove_keeps_config() {
        assert_eq!(
            remove_script(RemoveMode::Basic, "foo", &cfg()),
            "dnf remove -y -- 'foo'"
        );
    }

    #[test]
    fn reset_removes_rpm_config_files() {
        assert_eq!(
            remove_script(RemoveMode::Reset, "foo", &cfg()),
            "dnf remove -y -- 'foo' && rm -f -- '/etc/foo.conf' '/etc/bar baz.conf'"
        );
    }

    #[test]
    fn clean_autoremoves_but_keeps_config() {
        assert_eq!(
            remove_script(RemoveMode::Clean, "foo", &cfg()),
            "dnf remove -y -- 'foo' && dnf autoremove -y"
        );
    }

    #[test]
    fn force_falls_back_to_raw_rpm() {
        assert_eq!(
            remove_script(RemoveMode::Force, "foo", &cfg()),
            "dnf remove -y --skip-broken -- 'foo' || rpm -e --nodeps -- 'foo'"
        );
    }

    #[test]
    fn complete_combines_autoremove_and_config_cleanup() {
        assert_eq!(
            remove_script(RemoveMode::Complete, "foo", &cfg()),
            "dnf remove -y -- 'foo' && dnf autoremove -y && rm -f -- '/etc/foo.conf' '/etc/bar baz.conf'"
        );
    }

    #[test]
    fn operation_commands_follow_the_mapping_table() {
        let (_, up, _) = command_for(&Operation::SystemUpgrade, &[]);
        assert_eq!(
            up,
            [
                "env",
                "LC_ALL=C",
                "LANG=C",
                "dnf",
                "upgrade",
                "--refresh",
                "-y"
            ]
        );
        let (_, ds, _) = command_for(&Operation::SystemDowngrade, &[]);
        assert!(ds.windows(2).any(|w| w == ["dnf", "distro-sync"]));
        let (_, down, _) = command_for(
            &Operation::Downgrade {
                packages: vec!["foo".into(), "bar".into()],
            },
            &[],
        );
        assert!(down.windows(3).any(|w| w == ["dnf", "downgrade", "-y"]));
    }

    #[test]
    fn pump_uses_dnf_progress_parser_for_install_and_upgrade_not_pacman() {
        let dnf_transcript = b"\
Dependencies resolved.\n\
Transaction Summary\n\
Install  1 Package\n\
Downloading Packages:\n\
[1/1] htop-3.3.0-1.fc41.x86_64.rpm 1.2 MB/s | 180 kB 00:00\n\
Running transaction\n\
  Installing       : htop-3.3.0-1.fc41.x86_64  1/1\n\
Complete!\n";

        for kind in [Kind::Install, Kind::Upgrade] {
            let tracker = Arc::new(Mutex::new(ProgressTracker::new(kind, HashMap::new())));
            let events: Arc<Mutex<Vec<TxEvent>>> = Arc::default();
            let sink = events.clone();
            pump(
                std::io::Cursor::new(&dnf_transcript[..]),
                &move |ev| lock(&sink).push(ev),
                Some(tracker),
            );
            let collected = lock(&events);
            let progresses: Vec<f64> = collected
                .iter()
                .filter_map(|e| match e {
                    TxEvent::Progress(p) => Some(*p),
                    _ => None,
                })
                .collect();
            assert!(!progresses.is_empty(), "expected dnf progress events for {kind:?}");
            assert!(progresses.windows(2).all(|w| w[1] > w[0]));
            assert!(*progresses.last().unwrap() >= 0.9);
        }

        // Pacman transcript lines pumped through dnf's pipeline produce zero progress events.
        let pacman_transcript = b"\
resolving dependencies...\n\
looking for conflicting packages...\n\
Packages (1) htop-3.3.0-1\n\
checking keys in keyring\n\
(1/1) installing htop\n\
running post-transaction hooks\n";
        let tracker = Arc::new(Mutex::new(ProgressTracker::new(
            Kind::Upgrade,
            HashMap::new(),
        )));
        let events: Arc<Mutex<Vec<TxEvent>>> = Arc::default();
        let sink = events.clone();
        pump(
            std::io::Cursor::new(&pacman_transcript[..]),
            &move |ev| lock(&sink).push(ev),
            Some(tracker),
        );
        let collected = lock(&events);
        assert!(
            !collected.iter().any(|e| matches!(e, TxEvent::Progress(_))),
            "dnf pump must not parse pacman progress lines"
        );
    }
}
