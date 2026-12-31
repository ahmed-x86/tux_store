//! Read-only INI metadata reader for Flatpak `active/metadata`, `flatpak info -m`,
//! and `flatpak remote-info -m`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tux_abi::second_package_manager::SecondPackageScope;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ParsedMetadata {
    /// Section -> Key -> Value
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
    /// Number of non-empty, non-comment lines that could not be parsed cleanly.
    pub malformed: usize,
}

impl ParsedMetadata {
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.sections
            .get(section)
            .and_then(|s| s.get(key))
            .map(String::as_str)
    }

    pub fn section(&self, section: &str) -> Option<&BTreeMap<String, String>> {
        self.sections.get(section)
    }

    pub fn runtime(&self) -> Option<&str> {
        self.get("Application", "runtime")
            .or_else(|| self.get("Runtime", "runtime"))
    }

    pub fn eol(&self) -> Option<&str> {
        self.get("Application", "eol")
            .or_else(|| self.get("Runtime", "eol"))
            .or_else(|| self.get("Extra Data", "eol"))
    }

    pub fn eol_rebase(&self) -> Option<&str> {
        self.get("Application", "eol-rebase")
            .or_else(|| self.get("Runtime", "eol-rebase"))
            .or_else(|| self.get("Extra Data", "eol-rebase"))
    }
}

/// Parse Flatpak INI metadata safely, preserving unknown groups/keys and counting malformed lines.
pub fn parse_ini(input: &str) -> ParsedMetadata {
    let mut parsed = ParsedMetadata::default();
    let mut current_section: Option<String> = None;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 3 {
            let name = line[1..line.len() - 1].trim();
            if name.is_empty() {
                parsed.malformed += 1;
                current_section = None;
            } else {
                current_section = Some(name.to_string());
                parsed.sections.entry(name.to_string()).or_default();
            }
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.is_empty() {
                parsed.malformed += 1;
                continue;
            }
            if let Some(sec) = current_section.as_deref() {
                parsed
                    .sections
                    .entry(sec.to_string())
                    .or_default()
                    .insert(key.to_string(), val.to_string());
            } else {
                // Key-value outside any section header
                parsed.malformed += 1;
            }
        } else {
            parsed.malformed += 1;
        }
    }
    parsed
}

/// Locate and parse the installed `active/metadata` file for a ref if present.
pub fn read_installed_metadata(
    root: &Path,
    is_runtime: bool,
    native_id: &str,
    arch: Option<&str>,
    branch: Option<&str>,
) -> Option<ParsedMetadata> {
    let kind_dir = if is_runtime { "runtime" } else { "app" };
    let app_dir = root.join(kind_dir).join(native_id);
    if !app_dir.is_dir() {
        return None;
    }

    let mut candidates = Vec::new();
    if let (Some(a), Some(b)) = (arch, branch) {
        candidates.push(app_dir.join(a).join(b).join("active/metadata"));
    }
    if let Ok(arch_rd) = fs::read_dir(&app_dir) {
        for arch_entry in arch_rd.flatten() {
            if let Some(a) = arch {
                if arch_entry.file_name().to_string_lossy() != a {
                    continue;
                }
            }
            if let Ok(br_rd) = fs::read_dir(arch_entry.path()) {
                for br_entry in br_rd.flatten() {
                    if let Some(b) = branch {
                        if br_entry.file_name().to_string_lossy() != b {
                            continue;
                        }
                    }
                    let meta = br_entry.path().join("active/metadata");
                    if meta.is_file() && !candidates.contains(&meta) {
                        candidates.push(meta);
                    }
                }
            }
        }
    }

    for path in candidates {
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path) {
                return Some(parse_ini(&text));
            }
        }
    }
    None
}

/// Cache key helper if metadata cache is persisted on disk.
pub fn metadata_cache_path(
    cache_root: &Path,
    scope: &SecondPackageScope,
    id: &str,
) -> std::path::PathBuf {
    let safe_id: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    cache_root
        .join("meta")
        .join(format!("{}-{safe_id}.json", scope.key()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_counts_malformed_lines() {
        let ini = "\
garbage_outside_section
[Application]
name=org.mozilla.firefox
runtime=org.freedesktop.Platform/x86_64/24.08
=missing_key
not_a_key_value_line

[Context]
shared=network;ipc;
filesystems=home;xdg-download:ro;
";
        let m = parse_ini(ini);
        assert_eq!(m.get("Application", "name"), Some("org.mozilla.firefox"));
        assert_eq!(
            m.runtime(),
            Some("org.freedesktop.Platform/x86_64/24.08")
        );
        assert_eq!(m.get("Context", "shared"), Some("network;ipc;"));
        assert_eq!(m.malformed, 3);
    }
}
