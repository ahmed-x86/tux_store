//! Read-only access to dpkg's local database, without spawning a process.

use crate::info::{installed_size_kib, parse_stanzas, Fields};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct LocalPackage {
    pub name: String,
    pub version: String,
    pub description: String,
    pub installed_size: u64,
    pub section: String,
    pub depends: Vec<String>,
    pub auto_installed: bool,
    pub arch: String,
}

pub fn status_path() -> PathBuf {
    PathBuf::from("/var/lib/dpkg/status")
}

fn installed(fields: &Fields) -> bool {
    fields.get("Status").map(String::as_str).unwrap_or("") == "install ok installed"
}

fn from_fields(f: &Fields) -> Option<LocalPackage> {
    let name = f.get("Package")?.clone();
    Some(LocalPackage {
        name: name.clone(),
        version: f.get("Version").cloned().unwrap_or_default(),
        description: f.get("Description").cloned().unwrap_or_default(),
        installed_size: installed_size_kib(f) * 1024,
        section: f.get("Section").cloned().unwrap_or_default(),
        depends: crate::info::depends_names(f.get("Depends").map(String::as_str).unwrap_or("")),
        auto_installed: false,
        arch: f.get("Architecture").cloned().unwrap_or_default(),
    })
}

fn auto_set() -> HashSet<String> {
    let path = PathBuf::from("/var/lib/apt/extended_states");
    let Ok(text) = fs::read_to_string(path) else { return HashSet::new() };
    parse_stanzas(&text)
        .into_iter()
        .filter(|f| f.get("Auto-Installed").map(String::as_str) == Some("1"))
        .filter_map(|f| f.get("Package").cloned())
        .collect()
}

pub fn read_all() -> Vec<LocalPackage> {
    let Ok(text) = fs::read_to_string(status_path()) else { return Vec::new() };
    let auto = auto_set();
    let mut out: Vec<LocalPackage> = parse_stanzas(&text)
        .into_iter()
        .filter(installed)
        .filter_map(|f| from_fields(&f))
        .collect();
    for p in &mut out {
        p.auto_installed = auto.contains(&p.name);
    }
    out
}

pub fn installed_names() -> HashSet<String> {
    read_all().into_iter().map(|p| p.name).collect()
}

pub fn read_one(name: &str) -> Option<LocalPackage> {
    read_all().into_iter().find(|p| p.name == name)
}

/// `name -> installed package`, native architecture wins on multiarch systems.
pub fn map_all() -> HashMap<String, LocalPackage> {
    read_all().into_iter().map(|p| (p.name.clone(), p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "Package: bash\nEssential: yes\nStatus: install ok installed\nPriority: required\nSection: shells\nInstalled-Size: 1864\nVersion: 5.1-6ubuntu1.1\nArchitecture: amd64\nDepends: base-files (>= 2.1.12), debianutils (>= 2.15)\n\nPackage: removed-one\nStatus: deinstall ok config-files\nVersion: 1.0\n\n";

    #[test]
    fn parses_status() {
        let stanzas = parse_stanzas(STATUS);
        assert_eq!(stanzas.len(), 2);
        let p = from_fields(&stanzas[0]).unwrap();
        assert_eq!(p.name, "bash");
        assert_eq!(p.version, "5.1-6ubuntu1.1");
        assert_eq!(p.installed_size, 1864 * 1024);
        assert_eq!(p.depends, ["base-files", "debianutils"]);
        assert!(installed(&stanzas[0]));
        assert!(!installed(&stanzas[1]));
    }
}
