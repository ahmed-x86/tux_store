//! Run `dnf` / `rpm` with a hard timeout and without blocking on a full pipe.
//! Mirrors `tux-pacman::runner` and `tux-apt::runner` so callers get the same
//! `Captured` contract.

use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone)]
pub struct Captured {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
    pub timed_out: bool,
}

impl Captured {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// dnf cold-start performance is the main regression against pacman/apt, so
/// the read-only budgets are deliberately more generous than theirs.
pub const T_INFO: Duration = Duration::from_secs(30);
pub const T_PLAN: Duration = Duration::from_secs(60);
pub const T_SEARCH: Duration = Duration::from_secs(30);
pub const T_LIST: Duration = Duration::from_secs(60);
pub const T_CHECK: Duration = Duration::from_secs(120);
pub const T_GROUP: Duration = Duration::from_secs(60);

pub fn run(program: &str, args: &[&str], timeout: Duration) -> Captured {
    let mut child = match Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("LANGUAGE", "C")
        .env("DNF_NOCOLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return Captured {
                stderr: format!("failed to start {program}: {e}"),
                ..Captured::default()
            }
        }
    };

    let out_h = child.stdout.take().map(drain);
    let err_h = child.stderr.take().map(drain);
    let deadline = Instant::now() + timeout;
    let mut nap = 1u64;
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
                nap = nap.saturating_mul(2).min(20);
            }
            Err(_) => break None,
        }
    };
    let stdout = out_h.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err_h.and_then(|h| h.join().ok()).unwrap_or_default();
    Captured {
        stdout,
        stderr,
        code: status.and_then(|s| s.code()),
        timed_out,
    }
}

pub fn run_dnf(args: &[&str], timeout: Duration) -> Captured {
    run("dnf", args, timeout)
}

pub fn run_rpm(args: &[&str], timeout: Duration) -> Captured {
    run("rpm", args, timeout)
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut out = String::new();
        let _ = pipe.read_to_string(&mut out);
        out
    })
}

pub fn in_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}
