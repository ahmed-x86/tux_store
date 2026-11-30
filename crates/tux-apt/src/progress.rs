//! Monotonic 0..1 progress from apt/dpkg transcript lines.
//! Never reaches 1.0 — only a real successful exit may do that.

use std::collections::HashMap;
use tux_abi::text::strip_ansi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Install,
    Remove,
    Upgrade,
}

const CEILING: f64 = 0.98;

const MILESTONES: &[(&str, f64)] = &[
    ("reading package lists", 0.01),
    ("building dependency tree", 0.02),
    ("reading state information", 0.03),
    ("the following additional packages will be installed", 0.05),
    ("the following new packages will be installed", 0.06),
    ("need to get", 0.45),
    ("selecting previously unselected package", 0.55),
    ("preparing to unpack", 0.60),
    ("unpacking ", 0.65),
    ("setting up ", 0.80),
    ("processing triggers for", 0.96),
];

const REMOVE_MILESTONES: &[(&str, f64)] = &[
    ("reading package lists", 0.01),
    ("building dependency tree", 0.02),
    ("the following packages will be removed", 0.20),
    ("removing ", 0.65),
    ("processing triggers for", 0.92),
];

pub struct ProgressTracker {
    kind: Kind,
    floor: f64,
    last: f64,
    gets: usize,
    fetches: usize,
    unpacks: usize,
    setups: usize,
    total: usize,
}

impl ProgressTracker {
    pub fn new(kind: Kind, _weights: HashMap<String, u64>) -> Self {
        Self { kind, floor: 0.0, last: 0.0, gets: 0, fetches: 0, unpacks: 0, setups: 0, total: 0 }
    }

    pub fn feed_line(&mut self, raw: &str) -> Option<f64> {
        let line = strip_ansi(raw).to_lowercase();
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let table = if self.kind == Kind::Remove { REMOVE_MILESTONES } else { MILESTONES };
        for (phrase, floor) in table {
            if line.contains(phrase) {
                self.floor = self.floor.max(*floor);
            }
        }
        if line.starts_with("get:") || line.starts_with("hit:") {
            self.gets += 1;
        } else if line.starts_with("fetched ") {
            self.fetches += 1;
            self.floor = self.floor.max(0.50);
        } else if line.starts_with("unpacking ") {
            self.unpacks += 1;
        } else if line.starts_with("setting up ") {
            self.setups += 1;
        } else if let Some(n) = line.strip_prefix("0 upgraded, ").and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse::<usize>().ok()) {
            self.total = n;
        }
        let downloaded = if self.fetches > 0 { 0.50 } else if self.total > 0 && self.gets > 0 {
            0.05 + 0.45 * (self.gets.min(self.total) as f64 / self.total as f64)
        } else {
            0.0
        };
        let configured = if self.total > 0 {
            0.70 + 0.26 * (self.setups.min(self.total) as f64 / self.total as f64)
        } else if self.setups > 0 {
            0.85
        } else {
            0.0
        };
        let v = self.floor.max(downloaded).max(configured).min(CEILING);
        if v > self.last + 1e-6 {
            self.last = v;
            Some(v)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monotonic_and_capped() {
        let mut t = ProgressTracker::new(Kind::Install, HashMap::new());
        let mut last = 0.0;
        for line in [
            "Reading package lists...",
            "Building dependency tree...",
            "0 upgraded, 3 newly installed, 0 to remove.",
            "Get:1 http://archive.ubuntu.com/ubuntu jammy-updates/main curl amd64 [194 kB]",
            "Get:2 http://archive.ubuntu.com/ubuntu jammy-updates/main libcurl4 amd64 [341 kB]",
            "Fetched 12.3 MB in 2s",
            "Unpacking libcurl4 (7.81.0)",
            "Setting up libcurl4 (7.81.0)",
            "Setting up curl (7.81.0)",
            "Processing triggers for libc-bin (2.35)",
        ] {
            if let Some(v) = t.feed_line(line) {
                assert!(v >= last, "{v} < {last}");
                last = v;
            }
        }
        assert!(last <= CEILING);
        assert!(last > 0.9);
    }
}
