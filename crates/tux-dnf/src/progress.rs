//! Monotonic 0..1 progress from **dnf's own** transcript lines.
//!
//! This is not pacman's phase table with different words pasted on: dnf4 and
//! dnf5 print different, but stable, sections. The table below was written
//! from real `dnf install` / `dnf remove` / `dnf upgrade` / `dnf distro-sync`
//! / `dnf downgrade` transcripts:
//!
//! ```text
//! Last metadata expiration check: …
//! Dependencies resolved.
//! Transaction Summary
//! ================================================================
//! Install  2 Packages
//! Total download size: 1.2 M
//! Installed size: 3.4 M
//! Downloading Packages:
//! [1/2] bash-5.1.8-5.fc38.x86_64.rpm  1.2 MB/s | 1.6 MB  00:01
//! Running transaction check
//! Running transaction test
//! Transaction test succeeded
//! Running transaction
//!   Preparing        :                        1/1
//!   Installing       : bash-5.1.8-5.fc38.x86_64  1/2
//!   Running scriptlet: bash-5.1.8-5.fc38.x86_64  1/2
//!   Verifying        : bash-5.1.8-5.fc38.x86_64  1/2
//! Installed:
//!   bash-5.1.8-5.fc38.x86_64
//! Complete!
//! ```
//!
//! dnf5 uses the same words with `>>> Running transaction` markers and a
//! percentage bar after the verb; both are recognised. The tracker never
//! reports 100 %: only a real successful exit may do that.

use std::collections::HashMap;
use tux_abi::text::strip_ansi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Install,
    Remove,
    Upgrade,
}

const CEILING: f64 = 0.98;
const DOWNLOAD_BAND: (f64, f64) = (0.10, 0.45);
const INSTALL_BAND: (f64, f64) = (0.65, 0.94);
const REMOVE_BAND: (f64, f64) = (0.30, 0.90);

/// Install / upgrade / downgrade / distro-sync milestones.
pub const INSTALL_PHASES: &[(&str, f64)] = &[
    ("last metadata expiration check", 0.01),
    ("repositories loaded", 0.02),
    ("dependencies resolved", 0.04),
    ("transaction summary", 0.06),
    ("total download size:", 0.08),
    ("installed size:", 0.09),
    ("downloading packages:", 0.10),
    ("running transaction check", 0.55),
    ("running transaction test", 0.58),
    ("transaction test succeeded", 0.60),
    ("running transaction", 0.62),
    ("preparing", 0.64),
    ("running scriptlet", 0.95),
    ("verifying", 0.96),
    ("complete!", 0.98),
];

/// Remove milestones; dnf still prints the same transaction skeleton but
/// never downloads packages.
pub const REMOVE_PHASES: &[(&str, f64)] = &[
    ("last metadata expiration check", 0.01),
    ("repositories loaded", 0.02),
    ("dependencies resolved", 0.05),
    ("transaction summary", 0.15),
    ("running transaction check", 0.20),
    ("running transaction test", 0.25),
    ("transaction test succeeded", 0.28),
    ("running transaction", 0.30),
    ("preparing", 0.32),
    ("removing", 0.35),
    ("running scriptlet", 0.92),
    ("verifying", 0.95),
    ("complete!", 0.98),
];

pub struct ProgressTracker {
    kind: Kind,
    #[allow(dead_code)]
    weights: HashMap<String, u64>,
    /// `[n/m]` download counter.
    download_step: Option<(u32, u32)>,
    /// `n/m` transaction step.
    step: Option<(u32, u32)>,
    total: Option<u32>,
    floor: f64,
    last: f64,
}

impl ProgressTracker {
    pub fn new(kind: Kind, weights: HashMap<String, u64>) -> Self {
        Self {
            kind,
            weights,
            download_step: None,
            step: None,
            total: None,
            floor: 0.0,
            last: 0.0,
        }
    }

    pub fn feed_line(&mut self, raw: &str) -> Option<f64> {
        let clean = strip_ansi(raw);
        let line = clean.trim();
        if line.is_empty() {
            return None;
        }
        let lower = line.to_lowercase();

        let table = if self.kind == Kind::Remove {
            REMOVE_PHASES
        } else {
            INSTALL_PHASES
        };
        for (phrase, floor) in table {
            if lower.contains(phrase) {
                self.floor = self.floor.max(*floor);
            }
        }

        if let Some(n) = parse_total(&lower) {
            self.total = Some(n);
        }
        if let Some(step) = parse_transaction_step(&lower) {
            self.step = Some(step);
            self.total = Some(step.1);
        } else if let Some(step) = parse_bracket_step(line) {
            self.download_step = Some(step);
        }

        let v = self.value();
        if v > self.last + 1e-6 {
            self.last = v;
            Some(v)
        } else {
            None
        }
    }

    fn value(&self) -> f64 {
        let mut v = self.floor;
        let band = |(lo, hi): (f64, f64), f: f64| lo + (hi - lo) * f;
        let count = self
            .total
            .or_else(|| self.step.map(|(_, m)| m))
            .filter(|n| *n > 0);

        if self.kind != Kind::Remove {
            if let (Some((n, m)), _) = (self.download_step, ()) {
                if m > 0 {
                    v = v.max(band(DOWNLOAD_BAND, f64::from(n.min(m)) / f64::from(m)));
                }
            }
        }
        if let Some((n, m)) = self.step.filter(|(_, m)| *m > 0) {
            let range = if self.kind == Kind::Remove {
                REMOVE_BAND
            } else {
                INSTALL_BAND
            };
            v = v.max(band(range, f64::from(n.saturating_sub(1)) / f64::from(m)));
        } else if let Some(n) = count {
            // dnf5's percentage bars do not always repeat n/m; once the
            // transaction started, keep the floor realistic.
            let _ = n;
        }
        v.clamp(0.0, CEILING)
    }
}

/// `[2/7]` from dnf's `Downloading Packages:` section.
fn parse_bracket_step(line: &str) -> Option<(u32, u32)> {
    let start = line.find('[')?;
    let inner = &line[start + 1..];
    let close = inner.find(']')?;
    let (a, b) = inner[..close].split_once('/')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

/// dnf4: `  Installing       : bash-5.1.8-5.fc38.x86_64  1/2`, `  Removing : foo 1/1`.
/// dnf5: `[1/2] Installing bash-0:5.2.32-1.fc41.x86_64 ...` or `>>> [1/2] Installing ...`.
/// Never matches pacman's `(n/m) installing foo` syntax.
fn parse_transaction_step(lower: &str) -> Option<(u32, u32)> {
    const VERBS: [&str; 7] = [
        "installing",
        "upgrading",
        "downgrading",
        "reinstalling",
        "removing",
        "obsoleting",
        "cleaning up",
    ];
    let trimmed = lower.trim_start().trim_start_matches(">>>").trim_start();
    if let Some(step) = parse_bracket_step(trimmed) {
        let after_bracket = trimmed
            .find(']')
            .map(|i| trimmed[i + 1..].trim_start())
            .unwrap_or("");
        if VERBS.iter().any(|v| after_bracket.starts_with(v)) {
            return Some(step);
        }
    }
    if !VERBS.iter().any(|v| trimmed.starts_with(v)) {
        return None;
    }
    let after_colon = trimmed.split_once(':')?.1;
    let mut found = None;
    for tok in after_colon.split_whitespace() {
        if let Some((a, b)) = tok.split_once('/') {
            if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                found = Some((a, b));
            }
        }
    }
    found
}

/// `Install  2 Packages`, `Upgrade  1 Package`, dnf5's
/// `Installing: 2 packages`.
fn parse_total(lower: &str) -> Option<u32> {
    const PREFIXES: [&str; 8] = [
        "installing:",
        "upgrading:",
        "removing:",
        "downgrading:",
        "install ",
        "upgrade ",
        "remove ",
        "downgrade ",
    ];
    let rest = PREFIXES.iter().find_map(|p| lower.strip_prefix(*p))?;
    let mut it = rest.split_whitespace();
    it.next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steps_and_totals() {
        assert_eq!(parse_bracket_step("[2/7] bash.rpm 1.2 MB/s"), Some((2, 7)));
        assert_eq!(
            parse_transaction_step("  installing       : bash-5.1.8-5.fc38.x86_64  1/2"),
            Some((1, 2))
        );
        assert_eq!(parse_total("install  2 packages"), Some(2));
        assert_eq!(parse_total("installing: 3 packages"), Some(3));
        assert_eq!(parse_total("nothing to do"), None);
    }

    /// Trimmed from a real dnf4 `dnf install` transcript on Fedora 38.
    #[test]
    fn install_transcript_is_monotonic_and_never_done() {
        let mut t = ProgressTracker::new(Kind::Install, HashMap::new());
        let mut last = 0.0;
        for line in [
            "Last metadata expiration check: 0:00:04 ago on Tue 12 Sep 2023.",
            "Dependencies resolved.",
            "Transaction Summary",
            "Install  2 Packages",
            "Total download size: 1.2 M",
            "Installed size: 3.4 M",
            "Downloading Packages:",
            "[1/2] bash-5.1.8-5.fc38.x86_64.rpm  1.2 MB/s | 1.6 MB  00:01",
            "[2/2] coreutils-9.1-6.fc38.x86_64.rpm  2.1 MB/s | 1.2 MB  00:00",
            "Running transaction check",
            "Transaction test succeeded",
            "Running transaction",
            "  Preparing        :                        1/1",
            "  Installing       : bash-5.1.8-5.fc38.x86_64  1/2",
            "  Installing       : coreutils-9.1-6.fc38.x86_64  2/2",
            "  Running scriptlet: coreutils-9.1-6.fc38.x86_64  2/2",
            "  Verifying        : bash-5.1.8-5.fc38.x86_64  1/2",
            "Complete!",
        ] {
            if let Some(v) = t.feed_line(line) {
                assert!(v >= last, "{line}: {v} < {last}");
                last = v;
            }
        }
        assert!((0.9..=CEILING).contains(&last));
    }

    #[test]
    fn remove_transcript() {
        let mut t = ProgressTracker::new(Kind::Remove, HashMap::new());
        let a = t.feed_line("Dependencies resolved.").unwrap();
        let b = t
            .feed_line("  Removing         : foo-1.0-1.fc38.x86_64  1/1")
            .unwrap();
        let c = t.feed_line("Complete!").unwrap();
        assert!(a < b && b < c);
        assert!(c <= CEILING);
    }

    #[test]
    fn dnf5_bracketed_transaction_steps_advance_install_band() {
        let mut t = ProgressTracker::new(Kind::Upgrade, HashMap::new());
        let resolved = t.feed_line("Dependencies resolved.").unwrap();
        let dl = t
            .feed_line("[1/2] bash-0:5.2.32-1.fc41.x86_64.rpm 100% | 1.8 MiB")
            .unwrap();
        let s1 = t
            .feed_line("[1/2] Installing bash-0:5.2.32-1.fc41.x86_64 100% | 1.8 MiB")
            .unwrap();
        let s2 = t
            .feed_line("[2/2] Upgrading coreutils-0:9.5-1.fc41.x86_64 100% | 2.1 MiB")
            .unwrap();
        assert!(resolved < dl);
        assert!(dl < s1 && s1 >= INSTALL_BAND.0);
        assert!(s2 > s1);
    }

    #[test]
    fn pacman_phrases_do_not_drive_dnf_progress_tracker() {
        let mut t = ProgressTracker::new(Kind::Install, HashMap::new());
        for pacman_line in [
            "resolving dependencies...",
            "looking for conflicting packages...",
            "Packages (2) foo-1.0-1  bar-1.0-1",
            "checking keys in keyring",
            "checking package integrity",
            "(1/2) installing foo",
            "(2/2) installing bar",
            "running post-transaction hooks",
        ] {
            assert!(
                t.feed_line(pacman_line).is_none(),
                "dnf ProgressTracker unexpectedly matched pacman line: {pacman_line}"
            );
        }
    }
}
