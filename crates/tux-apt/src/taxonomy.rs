//! Side-menu data for apt:
//! - Repositories from `/etc/apt/sources.list` and `/etc/apt/sources.list.d`
//! - Groups from APT package `Section:` metadata (`/var/lib/apt/lists/*_Packages` + dpkg status)
//! - Categories from AppStream catalogs joined with available/installed APT packages

use crate::{localdb, queries};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use tux_abi::package_engine::TaxonomyPackages;
use tux_abi::{paths, BackendKind, Package, Taxonomy, TaxonomyEntry, TaxonomyKind};

#[derive(Debug, Clone, Default)]
pub struct Repo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub suite: String,
    pub component: String,
    pub official: bool,
}

fn sources_files() -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from("/etc/apt/sources.list")];
    if let Ok(rd) = fs::read_dir("/etc/apt/sources.list.d") {
        let mut extra: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let s = p.to_string_lossy();
                s.ends_with(".list") || s.ends_with(".sources")
            })
            .collect();
        extra.sort();
        out.extend(extra);
    }
    out
}

fn is_official(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    host.contains("ubuntu.com") || host.contains("debian.org") || host.contains("linuxmint.com")
}

fn label_for(url: &str, suite: &str) -> String {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    if host.is_empty() {
        suite.to_string()
    } else {
        format!("{suite} · {host}")
    }
}

pub fn parse_deb822_sources(text: &str) -> Vec<Repo> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut uris = Vec::new();
        let mut suites = Vec::new();
        let mut components = Vec::new();
        let mut enabled = true;
        for line in block.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(v) = line.strip_prefix("Enabled:") {
                if matches!(v.trim().to_ascii_lowercase().as_str(), "no" | "false" | "0") {
                    enabled = false;
                }
            } else if let Some(v) = line.strip_prefix("URIs:") {
                uris.extend(v.split_whitespace().map(String::from));
            } else if let Some(v) = line.strip_prefix("Suites:") {
                suites.extend(v.split_whitespace().map(String::from));
            } else if let Some(v) = line.strip_prefix("Components:") {
                components.extend(v.split_whitespace().map(String::from));
            }
        }
        if !enabled {
            continue;
        }
        let comp = components.join(" ");
        for uri in &uris {
            for suite in &suites {
                let id = format!("{uri}/{suite}");
                out.push(Repo {
                    id,
                    title: label_for(uri, suite),
                    url: uri.clone(),
                    suite: suite.clone(),
                    component: comp.clone(),
                    official: is_official(uri),
                });
            }
        }
    }
    out
}

pub fn parse_one_line_sources(text: &str) -> Vec<Repo> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty()
            || line.starts_with('#')
            || !(line.starts_with("deb ") || line.starts_with("deb-src "))
        {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let _kind = tokens.next();
        // Skip optional `[arch=... signed-by=...]` bracket block.
        let mut uri = tokens.next().unwrap_or("");
        if uri.starts_with('[') {
            while !uri.ends_with(']') {
                let Some(next) = tokens.next() else { break };
                uri = next;
            }
            uri = tokens.next().unwrap_or("");
        }
        let suite = tokens.next().unwrap_or("");
        let component = tokens.next().unwrap_or("");
        if uri.is_empty() || suite.is_empty() {
            continue;
        }
        let id = if component.is_empty() {
            format!("{uri} {suite}")
        } else {
            format!("{uri} {suite}/{component}")
        };
        out.push(Repo {
            id,
            title: label_for(uri, suite),
            url: uri.to_string(),
            suite: suite.to_string(),
            component: component.to_string(),
            official: is_official(uri),
        });
    }
    out
}

pub fn repositories() -> Vec<Repo> {
    let mut out = Vec::new();
    for file in sources_files() {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        if file.to_string_lossy().ends_with(".sources") {
            out.extend(parse_deb822_sources(&text));
        } else {
            out.extend(parse_one_line_sources(&text));
        }
    }
    out
}

pub fn counts(packages: usize, installed: usize) -> String {
    let p = if packages == 1 { "package" } else { "packages" };
    format!("{packages} {p} · {installed} installed")
}

#[derive(Debug, Clone, Default)]
pub struct AptPkgMeta {
    pub name: String,
    pub version: String,
    pub section: String,
    pub description: String,
    pub repo: String,
}

/// Parse Debian `Packages` stanza stream (`Package`, `Version`, `Section`, `Description`).
pub fn parse_packages_index(text: &str, repo_label: &str) -> Vec<AptPkgMeta> {
    let mut out = Vec::new();
    let mut name = String::new();
    let mut version = String::new();
    let mut section = String::new();
    let mut description = String::new();

    let flush = |out: &mut Vec<AptPkgMeta>,
                 name: &mut String,
                 version: &mut String,
                 section: &mut String,
                 description: &mut String| {
        if !name.is_empty() && tux_abi::text::is_valid_package_name(name) {
            out.push(AptPkgMeta {
                name: std::mem::take(name),
                version: std::mem::take(version),
                section: std::mem::take(section),
                description: std::mem::take(description),
                repo: repo_label.to_string(),
            });
        } else {
            name.clear();
            version.clear();
            section.clear();
            description.clear();
        }
    };

    for line in text.lines() {
        if line.trim().is_empty() {
            flush(
                &mut out,
                &mut name,
                &mut version,
                &mut section,
                &mut description,
            );
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let v = v.trim();
            match k.trim() {
                "Package" => name = v.to_string(),
                "Version" => version = v.to_string(),
                "Section" => section = v.to_string(),
                "Description" => description = v.to_string(),
                _ => {}
            }
        }
    }
    flush(
        &mut out,
        &mut name,
        &mut version,
        &mut section,
        &mut description,
    );
    out
}

fn repo_key_from_list_filename(path: &Path) -> String {
    let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    file.trim_end_matches("_Packages")
        .replace('_', " ")
}

fn list_matches_repo(list_filename: &str, repo: &Repo) -> bool {
    let host = repo
        .url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    (!host.is_empty() && list_filename.contains(host))
        && (repo.suite.is_empty() || list_filename.contains(&repo.suite))
}

#[derive(Debug, Default, Clone)]
pub struct AptIndex {
    pub repos: Vec<Repo>,
    pub packages: HashMap<String, AptPkgMeta>,
    pub repo_packages: HashMap<String, Vec<String>>,
    pub sections: BTreeMap<String, Vec<String>>,
    pub installed: HashMap<String, localdb::LocalPackage>,
    pub available_names: HashSet<String>,
}

impl AptIndex {
    pub fn load() -> Self {
        let repos = repositories();
        let installed = localdb::map_all();
        let mut available_names: HashSet<String> = installed.keys().cloned().collect();
        available_names.extend(queries::available_names());

        let mut packages: HashMap<String, AptPkgMeta> = HashMap::new();
        let mut repo_packages: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut sections: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        if let Ok(rd) = fs::read_dir("/var/lib/apt/lists") {
            let mut list_files: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.ends_with("_Packages"))
                })
                .collect();
            list_files.sort();
            for file in list_files {
                let Ok(text) = fs::read_to_string(&file) else {
                    continue;
                };
                let fname = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let matched_repo_id = repos
                    .iter()
                    .find(|r| list_matches_repo(fname, r))
                    .map(|r| r.id.clone());
                let repo_label = matched_repo_id
                    .clone()
                    .unwrap_or_else(|| repo_key_from_list_filename(&file));
                for meta in parse_packages_index(&text, &repo_label) {
                    available_names.insert(meta.name.clone());
                    if let Some(ref rid) = matched_repo_id {
                        repo_packages
                            .entry(rid.clone())
                            .or_default()
                            .insert(meta.name.clone());
                    }
                    if !meta.section.is_empty() {
                        let sec = normalize_section(&meta.section);
                        sections.entry(sec).or_default().insert(meta.name.clone());
                    }
                    packages.entry(meta.name.clone()).or_insert(meta);
                }
            }
        }

        // Ensure installed packages are always represented in sections & metadata.
        for (name, local) in &installed {
            if !local.section.is_empty() {
                let sec = normalize_section(&local.section);
                sections.entry(sec).or_default().insert(name.clone());
            }
            packages.entry(name.clone()).or_insert_with(|| AptPkgMeta {
                name: name.clone(),
                version: local.version.clone(),
                section: local.section.clone(),
                description: local.description.clone(),
                repo: "local".into(),
            });
        }

        AptIndex {
            repos,
            packages,
            repo_packages: repo_packages
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().collect()))
                .collect(),
            sections: sections
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().collect()))
                .collect(),
            installed,
            available_names,
        }
    }

    pub fn is_installed(&self, name: &str) -> bool {
        self.installed.contains_key(name)
    }

    pub fn has_package(&self, name: &str) -> bool {
        self.available_names.contains(name) || self.installed.contains_key(name)
    }

    /// Build a package row from repository metadata, letting apt's own version
    /// comparator decide whether the installed copy is older.
    fn package_from_meta(&self, meta: &AptPkgMeta) -> Package {
        let mut p = Package {
            name: meta.name.clone(),
            title: String::new(),
            repo: if meta.repo.is_empty() {
                meta.section.clone()
            } else {
                meta.repo.clone()
            },
            version: meta.version.clone(),
            description: meta.description.clone(),
            installed: self.is_installed(&meta.name),
            ..Default::default()
        };
        match self.installed.get(&meta.name) {
            Some(local) => {
                let newer = crate::vercmp::vercmp(&meta.version, &local.version)
                    == std::cmp::Ordering::Greater;
                p.set_installed_version(local.version.clone(), newer);
            }
            None => p.set_installed_version(String::new(), false),
        }
        p
    }

    pub fn package(&self, name: &str) -> Package {
        if let Some(meta) = self.packages.get(name) {
            return self.package_from_meta(meta);
        }
        if let Some(local) = self.installed.get(name) {
            let mut p = Package {
                name: local.name.clone(),
                title: String::new(),
                repo: if local.section.is_empty() {
                    "local".into()
                } else {
                    local.section.clone()
                },
                version: local.version.clone(),
                description: local.description.clone(),
                installed: true,
                ..Default::default()
            };
            p.set_installed_version(local.version.clone(), false);
            return p;
        }
        Package {
            name: name.to_string(),
            repo: "external".into(),
            version: "unknown".into(),
            installed: false,
            ..Default::default()
        }
    }
}

fn normalize_section(raw: &str) -> String {
    raw.rsplit('/')
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase()
}

fn section_title(id: &str) -> String {
    tux_abi::text::prettify_name(id)
}

pub fn repository_entries(
    index: &AptIndex,
    hidden: &tux_abi::hidden::HiddenPackages,
) -> Vec<TaxonomyEntry> {
    index
        .repos
        .iter()
        .map(|r| {
            let pkgs = index.repo_packages.get(&r.id);
            let visible_count = pkgs
                .map(|list| list.iter().filter(|p| !hidden.is_hidden(p)).count())
                .unwrap_or(0);
            let installed_count = pkgs
                .map(|list| {
                    list.iter()
                        .filter(|p| !hidden.is_hidden(p) && index.is_installed(p))
                        .count()
                })
                .unwrap_or_else(|| index.installed.len());
            TaxonomyEntry {
                id: r.id.clone(),
                title: r.title.clone(),
                subtitle: if visible_count > 0 {
                    counts(visible_count, installed_count)
                } else {
                    format!("{installed_count} installed")
                },
                badge: if r.official { "Official" } else { "Third-party" }.into(),
                packages: visible_count,
                installed: installed_count,
                ..Default::default()
            }
        })
        .collect()
}

pub fn group_entries(
    index: &AptIndex,
    hidden: &tux_abi::hidden::HiddenPackages,
) -> Vec<TaxonomyEntry> {
    index
        .sections
        .iter()
        .filter_map(|(sec, members)| {
            let visible: Vec<&String> =
                members.iter().filter(|m| !hidden.is_hidden(m)).collect();
            if visible.is_empty() {
                return None;
            }
            let installed = visible.iter().filter(|m| index.is_installed(m)).count();
            let all_installed = installed == visible.len();
            Some(TaxonomyEntry {
                id: sec.clone(),
                title: section_title(sec),
                subtitle: counts(visible.len(), installed),
                badge: if all_installed {
                    "Installed".into()
                } else {
                    String::new()
                },
                packages: visible.len(),
                installed,
                ..Default::default()
            })
        })
        .collect()
}

#[derive(Default)]
struct Categories {
    entries: Vec<TaxonomyEntry>,
    raw: Vec<(String, usize)>,
    source: String,
    packages: HashMap<String, Vec<String>>,
    names: HashMap<String, (String, String)>,
    scripts: HashMap<String, Package>,
}

fn category_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn category_matches(id: &str, title: &str, target: &str) -> bool {
    let id = id.strip_prefix("raw:").unwrap_or(id);
    let target = target.trim();
    !target.is_empty()
        && (id.eq_ignore_ascii_case(target)
            || title.eq_ignore_ascii_case(target)
            || category_key(id) == category_key(target)
            || category_key(title) == category_key(target))
}

fn custom_category_matches(l: &tux_abi::addon_category::LoadedCategory, target: &str) -> bool {
    let c = &l.category;
    let target = target.trim();
    !target.is_empty()
        && (c.id.eq_ignore_ascii_case(target)
            || c.title.eq_ignore_ascii_case(target)
            || category_key(&c.id) == category_key(target)
            || category_key(&c.title) == category_key(target))
}

fn find_bucket(
    buckets: &[tux_appstream::Bucket],
    addon: &[tux_abi::addon_category::LoadedCategory],
    target: &str,
) -> Option<usize> {
    if let Some(i) = addon
        .iter()
        .position(|l| custom_category_matches(l, target))
    {
        return Some(i);
    }
    buckets[addon.len()..]
        .iter()
        .position(|b| category_matches(&b.id, &b.title, target))
        .map(|i| i + addon.len())
}

fn build_categories(index: &AptIndex) -> Categories {
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Apt);
    let (mut discovered, components) = tux_appstream::discover_with_components(&paths::cache_dir());
    let names: HashMap<String, (String, String)> = components
        .iter()
        .map(|c| (c.pkg.clone(), (c.name.clone(), c.summary.clone())))
        .collect();

    let addon_categories = tux_abi::addon_category::load_all_for(BackendKind::Apt);
    let mut buckets: Vec<tux_appstream::Bucket> = addon_categories
        .iter()
        .map(|l| tux_appstream::Bucket {
            id: format!("addon:{}", l.category.id),
            title: l.category.title.clone(),
            icon: tux_abi::addon_category::category_icon_key(&l.category.id),
            depth: 0,
            parent: String::new(),
            packages: Vec::new(),
        })
        .collect();
    buckets.append(&mut discovered.buckets);
    discovered.buckets = buckets;

    let loaded_scripts = tux_abi::script::load_all_for(BackendKind::Apt);
    let scripts: HashMap<String, Package> = loaded_scripts
        .iter()
        .map(|l| (l.script.id.clone(), l.script.package()))
        .collect();
    for loaded in &loaded_scripts {
        let Some(pkg) = scripts.get(&loaded.script.id) else {
            continue;
        };
        if hidden.is_hidden(&pkg.name) || (!pkg.title.is_empty() && hidden.is_hidden(&pkg.title)) {
            continue;
        }
        for target in loaded.script.category_list() {
            let Some(i) = find_bucket(&discovered.buckets, &addon_categories, &target) else {
                continue;
            };
            let bucket = &mut discovered.buckets[i];
            if !bucket.packages.iter().any(|p| p == &pkg.name) {
                bucket.packages.push(pkg.name.clone());
            }
        }
    }

    let is_hidden = |p: &str| {
        hidden.is_hidden(p)
            || names
                .get(p)
                .is_some_and(|(title, _)| hidden.is_hidden(title))
    };

    let mut category_packages = HashMap::new();
    let mut categories = Vec::new();
    for bucket in &discovered.buckets {
        let pkgs: Vec<String> = bucket
            .packages
            .iter()
            .filter(|p| !is_hidden(p) && (scripts.contains_key(p.as_str()) || index.has_package(p)))
            .cloned()
            .collect();
        if pkgs.is_empty() {
            continue;
        }
        let installed = pkgs
            .iter()
            .filter(|p| {
                scripts
                    .get(p.as_str())
                    .map_or_else(|| index.is_installed(p), |s| s.installed)
            })
            .count();
        category_packages.insert(bucket.id.clone(), pkgs.clone());
        categories.push(TaxonomyEntry {
            id: bucket.id.clone(),
            title: bucket.title.clone(),
            subtitle: counts(pkgs.len(), installed),
            badge: if bucket.id.starts_with("addon:") {
                "Add-on category".into()
            } else {
                String::new()
            },
            packages: pkgs.len(),
            installed,
            icon: bucket.icon.clone(),
            depth: bucket.depth,
            parent: bucket.parent.clone(),
            ..Default::default()
        });
    }

    Categories {
        entries: categories,
        raw: discovered.raw,
        source: discovered.source,
        packages: category_packages,
        names,
        scripts,
    }
}

#[derive(Default)]
pub struct AptTaxonomyState {
    pub message: Taxonomy,
    pub index: AptIndex,
    pub category_packages: HashMap<String, Vec<String>>,
    pub names: HashMap<String, (String, String)>,
    pub scripts: HashMap<String, Package>,
}

impl AptTaxonomyState {
    pub fn section_entries(&self, kind: TaxonomyKind) -> Vec<TaxonomyEntry> {
        match kind {
            TaxonomyKind::Category => self.message.categories.clone(),
            TaxonomyKind::Group => self.message.groups.clone(),
            TaxonomyKind::Repository => self.message.repositories.clone(),
        }
    }
}

pub fn build_section(kind: TaxonomyKind) -> AptTaxonomyState {
    let index = AptIndex::load();
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Apt);
    match kind {
        TaxonomyKind::Repository => AptTaxonomyState {
            message: Taxonomy {
                repositories: repository_entries(&index, &hidden),
                ..Default::default()
            },
            index,
            ..Default::default()
        },
        TaxonomyKind::Group => AptTaxonomyState {
            message: Taxonomy {
                groups: group_entries(&index, &hidden),
                ..Default::default()
            },
            index,
            ..Default::default()
        },
        TaxonomyKind::Category => {
            let cat = build_categories(&index);
            AptTaxonomyState {
                message: Taxonomy {
                    categories: cat.entries,
                    raw_categories: cat.raw,
                    category_source: cat.source,
                    ..Default::default()
                },
                index,
                category_packages: cat.packages,
                names: cat.names,
                scripts: cat.scripts,
            }
        }
    }
}

pub fn build() -> AptTaxonomyState {
    let index = AptIndex::load();
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Apt);
    let categories = build_categories(&index);
    let message = Taxonomy {
        repositories: repository_entries(&index, &hidden),
        groups: group_entries(&index, &hidden),
        categories: categories.entries,
        raw_categories: categories.raw,
        category_source: categories.source,
    };
    AptTaxonomyState {
        message,
        index,
        category_packages: categories.packages,
        names: categories.names,
        scripts: categories.scripts,
    }
}

fn display_name(p: &Package) -> &str {
    if p.title.is_empty() {
        &p.name
    } else {
        &p.title
    }
}

fn sort_by_display(list: &mut [Package]) {
    list.sort_by(|a, b| {
        b.installed
            .cmp(&a.installed)
            .then_with(|| {
                display_name(a)
                    .to_lowercase()
                    .cmp(&display_name(b).to_lowercase())
            })
            .then_with(|| a.name.cmp(&b.name))
    });
}

pub fn packages_for_list(
    state: &AptTaxonomyState,
    kind: TaxonomyKind,
    id: &str,
) -> TaxonomyPackages {
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Apt);
    let list: Vec<Package> = match kind {
        TaxonomyKind::Repository => state
            .index
            .repo_packages
            .get(id)
            .map(|pkgs| {
                pkgs.iter()
                    .filter(|p| !hidden.is_hidden(p))
                    .map(|p| state.index.package(p))
                    .collect()
            })
            .unwrap_or_default(),
        TaxonomyKind::Group => state
            .index
            .sections
            .get(id)
            .map(|pkgs| {
                pkgs.iter()
                    .filter(|p| !hidden.is_hidden(p))
                    .map(|p| state.index.package(p))
                    .collect()
            })
            .unwrap_or_default(),
        TaxonomyKind::Category => state
            .category_packages
            .get(id)
            .map(|pkgs| {
                pkgs.iter()
                    .filter(|p| !hidden.is_hidden(p))
                    .map(|p| {
                        if let Some(pkg) = state.scripts.get(p) {
                            return pkg.clone();
                        }
                        let mut pkg = state.index.package(p);
                        if let Some((name, summary)) = state.names.get(p) {
                            pkg.title = name.clone();
                            if pkg.description.is_empty() {
                                pkg.description = summary.clone();
                            }
                        }
                        pkg
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };

    let mut list = hidden.filter_packages(list);
    let installed = list.iter().filter(|p| p.installed).count();
    sort_by_display(&mut list);
    let title = match kind {
        TaxonomyKind::Category => state
            .message
            .categories
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.title.clone())
            .unwrap_or_else(|| id.to_string()),
        TaxonomyKind::Group => section_title(id),
        TaxonomyKind::Repository => state
            .index
            .repos
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.title.clone())
            .unwrap_or_else(|| id.to_string()),
    };
    TaxonomyPackages {
        kind,
        id: id.to_string(),
        title,
        subtitle: counts(list.len(), installed),
        packages: list,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_one_line_sources() {
        let text = "# comment\ndeb http://archive.ubuntu.com/ubuntu jammy main restricted\ndeb [arch=amd64] https://dl.example.com/deb stable main\n";
        let repos = parse_one_line_sources(text);
        assert_eq!(repos.len(), 2);
        assert!(repos[0].official);
        assert_eq!(repos[0].suite, "jammy");
        assert!(!repos[1].official);
        assert_eq!(repos[1].suite, "stable");
    }

    #[test]
    fn parses_deb822_sources_and_packages_index() {
        let text = "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu\nSuites: noble noble-updates\nComponents: main universe\n\nEnabled: no\nURIs: http://disabled.example.com\nSuites: test\n";
        let repos = parse_deb822_sources(text);
        assert_eq!(repos.len(), 2);
        assert!(repos.iter().all(|r| r.official));

        let idx_text = "Package: vim\nVersion: 2:9.1-1\nSection: universe/editors\nDescription: Vi IMproved\n\nPackage: gimp\nVersion: 2.10-1\nSection: graphics\nDescription: GNU Image Manipulation Program\n";
        let parsed = parse_packages_index(idx_text, "ubuntu");
        assert_eq!(parsed.len(), 2);
        assert_eq!(normalize_section(&parsed[0].section), "editors");
        assert_eq!(normalize_section(&parsed[1].section), "graphics");
    }
}
