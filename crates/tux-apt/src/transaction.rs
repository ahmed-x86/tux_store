//! Privileged apt transactions through the same pty pipeline pacman uses.

use crate::progress::{Kind, ProgressTracker};
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tux_abi::stream::{LineSplitter, Utf8Stream};
use tux_abi::sync::lock;
use tux_abi::text::shell_quote;
use tux_abi::{Operation, RemoveMode};

#[derive(Debug, Clone)]
pub enum TxEvent {
    Output(String),
    Progress(f64),
}

/// Map a `RemoveMode` to apt. `Force` uses dpkg directly.
fn remove_args(mode: RemoveMode, name: &str) -> Vec<String> {
    match mode {
        RemoveMode::Basic => vec!["-y", "remove", "--", name].into_iter().map(String::from).collect(),
        RemoveMode::Reset => vec!["-y", "purge", "--", name].into_iter().map(String::from).collect(),
        RemoveMode::Clean => vec!["-y", "remove", "--auto-remove", "--", name].into_iter().map(String::from).collect(),
        RemoveMode::Force => vec!["--remove", "--force-depends", "--", name].into_iter().map(String::from).collect(),
        RemoveMode::Complete => vec!["-y", "purge", "--auto-remove", "--", name].into_iter().map(String::from).collect(),
    }
}

fn command_for(op: &Operation) -> (&'static str, Vec<String>, Kind) {
    let common = [
        "env", "LC_ALL=C", "DEBIAN_FRONTEND=noninteractive",
        "APT_LISTCHANGES_FRONTEND=none", "NEEDRESTART_MODE=a",
    ];
    let (program, args, kind) = match op {
        Operation::Install { name } => (
            "apt-get",
            vec!["-y", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold", "install", "--", name].into_iter().map(String::from).collect(),
            Kind::Install,
        ),
        Operation::Remove { name, mode } => {
            let program = if *mode == RemoveMode::Force { "dpkg" } else { "apt-get" };
            (program, remove_args(*mode, name), Kind::Remove)
        }
        Operation::SystemUpgrade => (
            "sh",
            vec!["-c".into(), "apt-get -y -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold update && apt-get -y dist-upgrade".into()],
            Kind::Upgrade,
        ),
        Operation::SystemDowngrade => (
            "apt-get",
            vec!["-y", "--allow-downgrades", "install"].into_iter().map(String::from).collect(),
            Kind::Upgrade,
        ),
        Operation::Downgrade { packages } => (
            "apt-get",
            {
                let mut a: Vec<String> = vec!["-y".into(), "--allow-downgrades".into(), "install".into()];
                a.extend(packages.iter().cloned());
                a
            },
            Kind::Upgrade,
        ),
        Operation::InstallFile { path } => (
            "apt-get",
            vec!["-y", "install", path].into_iter().map(String::from).collect(),
            Kind::Install,
        ),
    };
    let mut full: Vec<String> = common.iter().map(|s| s.to_string()).collect();
    full.push(program.to_string());
    full.extend(args);
    (program, full, kind)
}

pub fn run_transaction(op: &Operation, weights: &HashMap<String, u64>, emit: Arc<dyn Fn(TxEvent) + Send + Sync>) -> i32 {
    let (_, argv, kind) = command_for(op);
    let is_root = unsafe { libc::geteuid() } == 0;
    let (program, args): (String, Vec<String>) =
        if let Some(script_bin) = tux_abi::paths::find_script_binary() {
            let inner = argv.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" ");
            if is_root {
                (script_bin, vec!["-qec".to_string(), inner, "/dev/null".to_string()])
            } else {
                ("pkexec".to_string(), vec![script_bin, "-qec".to_string(), inner, "/dev/null".to_string()])
            }
        } else if is_root {
            let (first, rest) = argv.split_first().map_or(("env", &[][..]), |(f, r)| (f.as_str(), r));
            (first.to_string(), rest.to_vec())
        } else {
            ("pkexec".to_string(), argv)
        };
    log::info!("starting apt transaction: {program} …");
    let mut child = match Command::new(&program)
        .args(&args)
        .stdin(Stdio::piped())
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
    if let Some(h) = out { let _ = h.join(); }
    if let Some(h) = err { let _ = h.join(); }
    code
}

fn pump<R: Read, F: Fn(TxEvent) + Sync + ?Sized>(mut reader: R, emit: &F, tracker: Option<Arc<Mutex<ProgressTracker>>>) {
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
