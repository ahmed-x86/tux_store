//! Privileged `pacman` CLI transactions through a pty (`script -qec`),
//! elevated via `pkexec` when not running as root.

use crate::progress::{Kind, ProgressTracker};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::stream::{LineSplitter, Utf8Stream};
use tux_abi::sync::lock;
use tux_abi::text::shell_quote;
use tux_abi::package_engine::{emit_output, emit_progress, TxEmitter, Weights};
use tux_abi::Operation;

fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() == 0 }
}

pub(crate) fn pacman_args(op: &Operation) -> (Kind, Vec<String>) {
    let mut args: Vec<String> = ["env", "LC_ALL=C", "pacman"].map(String::from).to_vec();
    let kind = match op {
        Operation::Install { name } => {
            args.extend(["-S", "--noconfirm", "--color=never", "--"].map(String::from));
            args.push(name.clone());
            Kind::Install
        }
        Operation::Remove { name, mode } => {
            args.extend([mode.flag(), "--noconfirm", "--color=never", "--"].map(String::from));
            args.push(name.clone());
            Kind::Remove
        }
        Operation::SystemUpgrade => {
            args.extend(["-Syu", "--noconfirm", "--color=never"].map(String::from));
            Kind::Upgrade
        }
        Operation::SystemDowngrade => {
            // A second `-u` asks pacman to replace newer local packages with
            // the repository versions.
            args.extend(["-Syuu", "--noconfirm", "--color=never"].map(String::from));
            Kind::Upgrade
        }
        Operation::Downgrade { packages } => {
            // Explicit targets: pacman installs the repository version of
            // exactly these packages (and resolves their dependencies).
            args.extend(["-S", "--noconfirm", "--color=never", "--"].map(String::from));
            args.extend(packages.iter().cloned());
            Kind::Upgrade
        }
        Operation::InstallFile { path } => {
            // pacman resolves missing dependencies from the sync databases.
            args.extend(["-U", "--noconfirm", "--color=never", "--"].map(String::from));
            args.push(path.clone());
            Kind::Upgrade
        }
    };
    (kind, args)
}

/// Run a `pacman` CLI transaction and return its exit code (`-1` if it could
/// not even be started).
pub fn run_transaction(op: &Operation, weights: &Weights, emit: &TxEmitter) -> i32 {
    let (kind, args) = pacman_args(op);
    let (program, argv): (String, Vec<String>) =
        if let Some(script_bin) = tux_abi::paths::find_script_binary() {
            let inner = args
                .iter()
                .map(|a| shell_quote(a))
                .collect::<Vec<_>>()
                .join(" ");
            if is_root() {
                (script_bin, vec!["-qec".into(), inner, "/dev/null".into()])
            } else {
                (
                    "pkexec".into(),
                    vec![script_bin, "-qec".into(), inner, "/dev/null".into()],
                )
            }
        } else if is_root() {
            let (first, rest) = args.split_first().map_or(("env", &[][..]), |(f, r)| (f.as_str(), r));
            (first.into(), rest.to_vec())
        } else {
            ("pkexec".into(), args)
        };
    log::info!("starting {program} {argv:?}");

    // stdin stays open (never written): `script` would otherwise see EOF and
    // may tear the pty down before pacman is finished.
    let mut child = match Command::new(&program)
        .args(&argv)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            emit_output(emit, format!("failed to start {program}: {e}\n"));
            return -1;
        }
    };
    let _stdin_guard = child.stdin.take();

    let tracker = Arc::new(Mutex::new(ProgressTracker::new(kind, weights.clone())));
    let out_thread = child.stdout.take().map(|s| {
        let (emit, tracker) = (emit.clone(), tracker.clone());
        thread::spawn(move || pump(s, emit, Some(tracker)))
    });
    let err_thread = child.stderr.take().map(|s| {
        let emit = emit.clone();
        thread::spawn(move || pump(s, emit, None))
    });

    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    for h in [out_thread, err_thread].into_iter().flatten() {
        let _ = h.join();
    }
    log::info!("pacman transaction finished with exit code {code}");
    code
}

/// Forward everything `reader` produces and (for stdout) feed the progress
/// tracker line by line.
fn pump<R: Read>(mut reader: R, emit: TxEmitter, tracker: Option<Arc<Mutex<ProgressTracker>>>) {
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
        if let Some(tracker) = &tracker {
            for line in splitter.push(&text) {
                let fraction = lock(tracker).feed_line(&line);
                if let Some(fraction) = fraction {
                    emit_progress(&emit, fraction);
                }
            }
        }
        emit_output(&emit, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tux_abi::RemoveMode;

    #[test]
    fn builds_pacman_command_lines() {
        let (kind, args) = pacman_args(&Operation::Install { name: "vlc".into() });
        assert_eq!(kind, Kind::Install);
        assert_eq!(
            args,
            ["env", "LC_ALL=C", "pacman", "-S", "--noconfirm", "--color=never", "--", "vlc"]
        );

        let (kind, args) = pacman_args(&Operation::Remove {
            name: "vlc".into(),
            mode: RemoveMode::Complete,
        });
        assert_eq!(kind, Kind::Remove);
        assert_eq!(
            args,
            ["env", "LC_ALL=C", "pacman", "-Rns", "--noconfirm", "--color=never", "--", "vlc"]
        );

        let (kind, args) = pacman_args(&Operation::SystemUpgrade);
        assert_eq!(kind, Kind::Upgrade);
        assert_eq!(
            args,
            ["env", "LC_ALL=C", "pacman", "-Syu", "--noconfirm", "--color=never"]
        );
    }
}
