//! Side-menu data for apt: repositories from `sources.list` / `sources.list.d`.
//! apt has no package groups, so Groups stay empty (APT capabilities do not
//! advertise that feature).

use std::fs;
use std::path::PathBuf;
use tux_abi::TaxonomyEntry;

#[derive(Debug, Clone, Default)]
pub struct Repo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub official: bool,
}

fn sources_files() -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from("/etc/apt/sources.list")];
    if let Ok(rd) = fs::read_dir("/etc/apt/sources.list.d") {
        for e in rd.flatten() {
            let p = e.path();
            let s = p.to_string_lossy();
            if s.ends_with(".list") || s.ends_with(".sources") {
                out.push(p);
            }
        }
    }
    out
}

fn is_official(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("");
    host.contains("ubuntu.com") || host.contains("debian.org") || host.contains("linuxmint.com")
}

fn label_for(url: &str, suite: &str) -> String {
    let host = url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("");
    if host.is_empty() { suite.to_string() } else { format!("{suite} · {host}") }
}

pub fn repositories() -> Vec<Repo> {
    let mut out = Vec::new();
    for file in sources_files() {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        if file.to_string_lossy().ends_with(".sources") {
            let mut uris: Vec<String> = Vec::new();
            let mut suites: Vec<String> = Vec::new();
            for line in text.lines() {
                let line = line.trim();
                if let Some(v) = line.strip_prefix("URIs:") { uris.push(v.trim().to_string()); }
                if let Some(v) = line.strip_prefix("Suites:") { suites.extend(v.split_whitespace().map(String::from)); }
            }
            for uri in &uris {
                for suite in &suites {
                    let id = format!("{}/{}", uri, suite);
                    out.push(Repo { id: id.clone(), title: label_for(uri, suite), url: uri.clone(), official: is_official(uri) });
                }
            }
        } else {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || !(line.starts_with("deb ") || line.starts_with("deb-src ")) {
                    continue;
                }
                let mut it = line.split_whitespace();
                let kind = it.next().unwrap_or("");
                let uri = it.next().unwrap_or("");
                let suite = it.next().unwrap_or("");
                let component = it.next().unwrap_or("");
                if kind.is_empty() || uri.is_empty() || suite.is_empty() {
                    continue;
                }
                let id = if component.is_empty() { format!("{} {}", uri, suite) } else { format!("{} {}/{}", uri, suite, component) };
                out.push(Repo { id: id.clone(), title: label_for(uri, suite), url: uri.to_string(), official: is_official(uri) });
            }
        }
    }
    out
}

pub fn repository_entries() -> Vec<TaxonomyEntry> {
    let installed = crate::localdb::installed_names().len();
    repositories()
        .into_iter()
        .map(|r| TaxonomyEntry {
            id: r.id,
            title: r.title,
            subtitle: format!("{installed} installed"),
            badge: if r.official { "Official" } else { "Third-party" }.into(),
            icon: String::new(),
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_one_line_sources() {
        let text = "# comment\ndeb http://archive.ubuntu.com/ubuntu jammy main restricted\n";
        let file = std::env::temp_dir().join("tux-apt-sources-test.list");
        fs::write(&file, text).unwrap();
        let mut r = Repo { id: String::new(), title: String::new(), url: String::new(), official: false };
        for line in text.lines() {
            if line.starts_with("deb ") {
                let mut it = line.split_whitespace();
                it.next();
                r.url = it.next().unwrap_or("").into();
                r.official = is_official(&r.url);
            }
        }
        assert!(r.official);
        fs::remove_file(file).ok();
    }
}
