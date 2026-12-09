//! Side-menu data for dnf: repositories from `/etc/yum.repos.d/*.repo`,
//! comps groups from `dnf group list` + `dnf group info`, and AppStream
//! categories joined with the dnf repository index.
//!
//! Unlike apt, dnf has real comps groups, so Groups is a first-class section
//! (`Capabilities::DNF.taxonomy_groups = true`). Nothing is hardcoded; the
//! only shipped tuning is `data/dnf/group-families.json`.

use crate::queries;
use crate::runner::{run_dnf, T_GROUP};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;
use tux_abi::backend::BackendKind;
use tux_abi::{paths, Message, Package, Taxonomy, TaxonomyEntry, TaxonomyKind};
use tux_abi::package_engine::TaxonomyPackages;

// ───────────────────────────── repositories ─────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub official: bool,
}

fn repo_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/etc/yum.repos.d") {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|e| e == "repo") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// INI sections of `*.repo` files, in file/registration order. Disabled
/// repos (`enabled=0`) are skipped, like dnf itself does.
pub fn parse_repo_text(text: &str) -> Vec<Repo> {
    let mut repos: Vec<Repo> = Vec::new();
    let mut current: Option<usize> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(id) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let id = id.trim();
            if id.is_empty() {
                current = None;
                continue;
            }
            repos.push(Repo {
                id: id.to_string(),
                title: id.to_string(),
                ..Default::default()
            });
            current = Some(repos.len() - 1);
            continue;
        }
        let Some(i) = current else { continue };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        match key.as_str() {
            "name" => repos[i].title = value.to_string(),
            "baseurl" => {
                if repos[i].url.is_empty() {
                    repos[i].url = value.split_whitespace().next().unwrap_or("").to_string();
                }
            }
            "metalink" | "mirrorlist" => {
                if repos[i].url.is_empty() {
                    repos[i].url = value.to_string();
                }
            }
            "enabled"
                if matches!(
                    value.to_ascii_lowercase().as_str(),
                    "0" | "false" | "no"
                ) =>
            {
                repos[i].id.clear()
            }
            _ => {}
        }
    }
    repos.retain(|r| !r.id.is_empty());
    for r in &mut repos {
        r.official = is_official(&r.url);
    }
    repos
}

/// Distro-owned hosts. The badge is a hint, never a security decision.
fn is_official(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    [
        "fedoraproject.org",
        "redhat.com",
        "centos.org",
        "rockylinux.org",
        "almalinux.org",
        "opensuse.org",
        "oracle.com",
        "amazonaws.com",
    ]
    .iter()
    .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

pub fn repositories() -> Vec<Repo> {
    let mut out = Vec::new();
    for file in repo_files() {
        if let Ok(text) = fs::read_to_string(&file) {
            out.extend(parse_repo_text(&text));
        }
    }
    out
}

// ───────────────────────────── the sync index ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPackage {
    pub name: String,
    pub repo: String,
    pub version: String,
}

/// Every available package, plus the installed set. Built from one
/// `dnf repoquery` and `rpm -qa`; the join table for repositories, groups and
/// categories.
#[derive(Debug, Default, Clone)]
pub struct SyncIndex {
    pub repos: Vec<String>,
    pub packages: Vec<SyncPackage>,
    by_name: HashMap<String, usize>,
    installed: HashMap<String, String>,
}

impl SyncIndex {
    pub fn load() -> Self {
        let repos: Vec<String> = repositories().into_iter().map(|r| r.id).collect();
        let installed: HashMap<String, String> = queries::installed_rows()
            .into_iter()
            .map(|(n, v, _)| (n, v))
            .collect();
        let packages: Vec<SyncPackage> = queries::sync_packages()
            .unwrap_or_default()
            .into_iter()
            .map(|(repo, name, version)| SyncPackage {
                name,
                repo,
                version,
            })
            .collect();
        let mut index = SyncIndex {
            repos,
            packages,
            by_name: HashMap::new(),
            installed,
        };
        for (i, p) in index.packages.iter().enumerate() {
            index.by_name.entry(p.name.clone()).or_insert(i);
        }
        for p in &index.packages {
            if !index.repos.iter().any(|r| r == &p.repo) {
                index.repos.push(p.repo.clone());
            }
        }
        index
    }

    pub fn get(&self, name: &str) -> Option<&SyncPackage> {
        self.by_name.get(name).map(|&i| &self.packages[i])
    }

    pub fn is_installed(&self, name: &str) -> bool {
        self.installed.contains_key(name)
    }

    /// Build a package row and let rpm's own version comparison decide
    /// whether the local copy is older than this sync version.
    fn package_of(&self, p: &SyncPackage) -> Package {
        let mut pkg = Package {
            name: p.name.clone(),
            repo: p.repo.clone(),
            version: p.version.clone(),
            installed: self.is_installed(&p.name),
            ..Default::default()
        };
        match self.installed.get(&p.name) {
            Some(local) => {
                let newer = crate::vercmp::vercmp_cmp(&p.version, local)
                    == std::cmp::Ordering::Greater;
                pkg.set_installed_version(local.clone(), newer);
            }
            None => pkg.set_installed_version(String::new(), false),
        }
        pkg
    }

    pub fn repo_packages(
        &self,
        repo: &str,
        hidden: &tux_abi::hidden::HiddenPackages,
    ) -> Vec<Package> {
        self.packages
            .iter()
            .filter(|p| p.repo == repo && !hidden.is_hidden(&p.name))
            .map(|p| self.package_of(p))
            .collect()
    }

    pub fn package(&self, name: &str) -> Package {
        if let Some(p) = self.get(name) {
            return self.package_of(p);
        }
        match self.installed.get(name) {
            Some(version) => {
                let mut pkg = Package {
                    name: name.to_string(),
                    repo: "local".into(),
                    version: version.clone(),
                    installed: true,
                    ..Default::default()
                };
                pkg.set_installed_version(version.clone(), false);
                pkg
            }
            None => Package {
                name: name.to_string(),
                repo: "external".into(),
                version: "unknown".into(),
                installed: false,
                ..Default::default()
            },
        }
    }

    pub fn repository_entries(
        &self,
        hidden: &tux_abi::hidden::HiddenPackages,
    ) -> Vec<TaxonomyEntry> {
        let official: BTreeSet<String> = repositories()
            .into_iter()
            .filter(|r| r.official)
            .map(|r| r.id)
            .collect();
        self.repos
            .iter()
            .map(|repo| {
                let list = self.repo_packages(repo, hidden);
                let installed = list.iter().filter(|p| p.installed).count();
                TaxonomyEntry {
                    id: repo.clone(),
                    title: repo.clone(),
                    subtitle: counts(list.len(), installed),
                    badge: if official.contains(repo) {
                        "Official".into()
                    } else {
                        "Third-party".into()
                    },
                    packages: list.len(),
                    installed,
                    ..Default::default()
                }
            })
            .collect()
    }
}

pub fn counts(packages: usize, installed: usize) -> String {
    let p = if packages == 1 { "package" } else { "packages" };
    format!("{packages} {p} · {installed} installed")
}

// ───────────────────────────── groups ─────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub title: String,
    /// What `dnf group info` accepts: the id when the list gave one, else the
    /// display name.
    pub query: String,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupRef {
    id: String,
    title: String,
    query: String,
}

/// `dnf group list --ids` (dnf4) and `dnf group list` (dnf4 / dnf5) output.
/// Accepts DNF4's `Group-Id:` / `Display Name (id)` lines as well as DNF5's
/// `ID  Name  Installed (yes|no)` table rows.
pub fn parse_group_list(text: &str) -> Vec<GroupRef> {
    let mut out: Vec<GroupRef> = Vec::new();
    let mut skip_environments = false;
    for raw in text.lines() {
        let line = tux_abi::text::strip_ansi(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.ends_with("environment groups:") {
            skip_environments = true;
            continue;
        }
        if lower.ends_with("groups:") {
            skip_environments = false;
            continue;
        }
        if skip_environments
            || line.starts_with("Last metadata")
            || line.starts_with("Updating and loading")
            || line == "Repositories loaded."
            || line.starts_with('=')
            || line.starts_with("---")
            || (lower.starts_with("id") && lower.contains("installed"))
        {
            continue;
        }
        if let Some(id) = line.strip_prefix("Group-Id:") {
            if let Some(last) = out.last_mut() {
                let id = id.trim();
                if !id.is_empty() {
                    last.id = id.to_string();
                    last.query = id.to_string();
                }
            }
            continue;
        }
        if line.starts_with("Group:") || line.starts_with("Description:") {
            continue;
        }

        // DNF5 3-column table: `development-tools   Development Tools   no`
        if !line.ends_with(')') {
            let trimmed_status = line
                .strip_suffix(" yes")
                .or_else(|| line.strip_suffix(" no"))
                .or_else(|| line.strip_suffix("\tyes"))
                .or_else(|| line.strip_suffix("\tno"));
            if let Some(rest) = trimmed_status {
                let rest = rest.trim();
                if let Some((id_tok, title_raw)) = rest.split_once(char::is_whitespace) {
                    let id = id_tok.trim();
                    let title = title_raw.trim();
                    if !id.is_empty()
                        && !title.is_empty()
                        && id
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    {
                        if !out.iter().any(|g| g.id == id || g.title == title) {
                            out.push(GroupRef {
                                id: id.to_string(),
                                title: title.to_string(),
                                query: id.to_string(),
                            });
                        }
                        continue;
                    }
                }
            }
        }

        // DNF4: `   Development Tools (development-tools)` or plain `   Development Tools`.
        let (title, id) = match line.rsplit_once('(') {
            Some((title, rest)) if rest.ends_with(')') => {
                let id = rest.trim_end_matches(')').trim();
                (title.trim(), id.to_string())
            }
            _ => (line, String::new()),
        };
        if title.is_empty() || title.eq_ignore_ascii_case("installed groups") {
            continue;
        }
        let id = if id.is_empty() {
            title
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
                .trim_matches('-')
                .to_string()
        } else {
            id
        };
        let query = if id.is_empty() {
            title.to_string()
        } else {
            id.clone()
        };
        if !out.iter().any(|g| g.id == id || g.title == title) {
            out.push(GroupRef {
                id,
                title: title.to_string(),
                query,
            });
        }
    }
    out
}

/// Package names under the `Mandatory/Default/Optional/Conditional Packages`
/// sections of `dnf group info` (both DNF4 indented lines and DNF5 `Key : val` / `: val` rows).
pub fn parse_group_info(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_packages = false;
    let push_token = |token: &str, out: &mut Vec<String>| {
        let name = strip_arch(token);
        if tux_abi::text::is_valid_package_name(name) && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    };
    for raw in text.lines() {
        let line = tux_abi::text::strip_ansi(raw);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("---") {
            continue;
        }
        if let Some((left, right)) = trimmed.split_once(':') {
            let key = left.trim().to_ascii_lowercase();
            let val = right.trim();
            if key.ends_with("packages") {
                in_packages = true;
                if let Some(tok) = val.split_whitespace().next() {
                    push_token(tok, &mut out);
                }
            } else if key.is_empty() && in_packages {
                if let Some(tok) = val.split_whitespace().next() {
                    push_token(tok, &mut out);
                }
            } else {
                in_packages = false;
            }
            continue;
        }
        if !in_packages || !line.starts_with(' ') {
            if !line.starts_with(' ') {
                in_packages = false;
            }
            continue;
        }
        if let Some(tok) = trimmed.split_whitespace().next() {
            push_token(tok, &mut out);
        }
    }
    out
}

fn strip_arch(token: &str) -> &str {
    const ARCHES: [&str; 8] = [
        "x86_64", "i686", "i386", "aarch64", "noarch", "ppc64le", "s390x", "armv7hl",
    ];
    for arch in ARCHES {
        if let Some(stem) = token.strip_suffix(&format!(".{arch}")) {
            if !stem.is_empty() {
                return stem;
            }
        }
    }
    token
}

/// Discover comps groups. `dnf group list --ids` gives the ids; one
/// `dnf group info <id>` per group gives its members, exactly the mapping
/// table's pair. Cold start is slower than pacman (many small processes):
/// documented in DNF_SYSTEM.md.
pub fn discover_groups() -> Vec<Group> {
    let mut list = run_dnf(&["group", "list", "--ids"], T_GROUP);
    let mut refs = parse_group_list(&list.stdout);
    if refs.is_empty() {
        list = run_dnf(&["group", "list"], T_GROUP);
        refs = parse_group_list(&list.stdout);
    }
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Dnf);
    let mut out = Vec::new();
    for r in refs {
        let info = run_dnf(&["group", "info", &r.query], T_GROUP);
        let members: Vec<String> = parse_group_info(&info.stdout)
            .into_iter()
            .filter(|m| !hidden.is_hidden(m))
            .collect();
        if members.is_empty() {
            continue;
        }
        out.push(Group {
            id: r.id,
            title: r.title,
            query: r.query,
            members,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

// ──────────────────── group families (data/dnf/group-families.json) ────────

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct FamilyConfig {
    pub min_family_size: usize,
    pub min_key_len: usize,
    pub never: BTreeSet<String>,
    pub aliases: BTreeMap<String, String>,
    pub force: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
    pub bundles: BTreeMap<String, Vec<String>>,
    pub package_manager: tux_abi::PackageManagers,
}

impl Default for FamilyConfig {
    fn default() -> Self {
        FamilyConfig {
            min_family_size: 2,
            min_key_len: 2,
            never: ["lib", "python", "perl", "ruby", "go", "rust"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            aliases: BTreeMap::new(),
            force: BTreeMap::new(),
            labels: BTreeMap::new(),
            bundles: BTreeMap::new(),
            package_manager: tux_abi::PackageManagers::default(),
        }
    }
}

impl FamilyConfig {
    pub fn load() -> Self {
        for shipped in [
            paths::config_dir().join("group-families.json"),
            paths::data_dir().join("group-families.json"),
        ] {
            let file = paths::for_backend(&shipped, BackendKind::Dnf);
            let file = if file.is_file() { file } else { shipped };
            if let Ok(text) = fs::read_to_string(&file) {
                match serde_json::from_str::<FamilyConfig>(&text) {
                    Ok(cfg) if cfg.package_manager.supports(BackendKind::Dnf) => return cfg,
                    Ok(_) => continue,
                    Err(e) => log::warn!("{}: {e}", file.display()),
                }
            }
        }
        FamilyConfig {
            package_manager: tux_abi::PackageManagers::new(vec![tux_abi::PackageManager::Dnf]),
            ..FamilyConfig::default()
        }
    }
}

pub fn tokens(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_is_digit = false;
    for ch in name.chars().map(|c| c.to_ascii_lowercase()) {
        if ch.is_ascii_alphanumeric() {
            let d = ch.is_ascii_digit();
            if !cur.is_empty() && d != cur_is_digit {
                out.push(std::mem::take(&mut cur));
            }
            cur_is_digit = d;
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn family_key(name: &str, cfg: &FamilyConfig) -> String {
    if let Some(k) = cfg.force.get(name) {
        return k.clone();
    }
    let first = tokens(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| name.to_string());
    cfg.aliases.get(&first).cloned().unwrap_or(first)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Family { key: String, groups: Vec<String> },
    Single(String),
}

impl Entry {
    fn key(&self) -> &str {
        match self {
            Entry::Family { key, .. } => key,
            Entry::Single(name) => name,
        }
    }
}

pub fn build_entries(groups: &BTreeSet<String>, cfg: &FamilyConfig) -> Vec<Entry> {
    let mut remaining = groups.clone();
    let mut entries = Vec::new();
    for (name, members) in &cfg.bundles {
        let present: Vec<String> = members
            .iter()
            .filter(|m| remaining.contains(*m))
            .cloned()
            .collect();
        for m in &present {
            remaining.remove(m);
        }
        if present.len() >= cfg.min_family_size {
            entries.push(Entry::Family {
                key: name.clone(),
                groups: present,
            });
        } else {
            entries.extend(present.into_iter().map(Entry::Single));
        }
    }
    let mut buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for g in &remaining {
        buckets
            .entry(family_key(g, cfg))
            .or_default()
            .push(g.clone());
    }
    for (key, members) in buckets {
        let ok = members.len() >= cfg.min_family_size
            && key.chars().count() >= cfg.min_key_len
            && !cfg.never.contains(&key)
            && !key.chars().all(|c| c.is_ascii_digit());
        if ok {
            entries.push(Entry::Family {
                key,
                groups: members,
            });
        } else {
            entries.extend(members.into_iter().map(Entry::Single));
        }
    }
    entries.sort_by(|a, b| a.key().cmp(b.key()));
    entries
}

pub fn group_entries(groups: &[Group], index: &SyncIndex) -> Vec<TaxonomyEntry> {
    let cfg = FamilyConfig::load();
    let by_id: BTreeMap<&str, &Group> = groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let names: BTreeSet<String> = groups.iter().map(|g| g.id.clone()).collect();
    let single = |g: &Group, depth: u32, parent: &str| -> TaxonomyEntry {
        let installed = g.members.iter().filter(|m| index.is_installed(m)).count();
        let all_installed = !g.members.is_empty() && installed == g.members.len();
        TaxonomyEntry {
            id: g.id.clone(),
            title: g.title.clone(),
            subtitle: counts(g.members.len(), installed),
            badge: if all_installed {
                "Installed".into()
            } else {
                String::new()
            },
            packages: g.members.len(),
            installed,
            depth,
            parent: parent.to_string(),
            ..Default::default()
        }
    };

    let mut out = Vec::new();
    for entry in build_entries(&names, &cfg) {
        match entry {
            Entry::Single(id) => {
                if let Some(g) = by_id.get(id.as_str()) {
                    out.push(single(g, 0, ""));
                }
            }
            Entry::Family {
                key,
                groups: members,
            } => {
                let mut ordered: Vec<String> =
                    members.iter().filter(|g| **g != key).cloned().collect();
                ordered.sort();
                if members.contains(&key) {
                    ordered.insert(0, key.clone());
                }
                let distinct: BTreeSet<&str> = members
                    .iter()
                    .filter_map(|id| by_id.get(id.as_str()))
                    .flat_map(|g| g.members.iter().map(String::as_str))
                    .collect();
                let installed = distinct.iter().filter(|m| index.is_installed(m)).count();
                let label = cfg.labels.get(&key).cloned().unwrap_or_else(|| key.clone());
                out.push(TaxonomyEntry {
                    id: key.clone(),
                    title: label,
                    subtitle: format!(
                        "{} groups · {} packages · {installed} installed",
                        members.len(),
                        distinct.len()
                    ),
                    badge: "Family".into(),
                    packages: distinct.len(),
                    installed,
                    expandable: true,
                    ..Default::default()
                });
                for id in ordered {
                    if let Some(g) = by_id.get(id.as_str()) {
                        out.push(single(g, 1, &key));
                    }
                }
            }
        }
    }
    out
}

// ───────────────────────────── categories ─────────────────────────────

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

fn build_categories(index: &SyncIndex) -> Categories {
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Dnf);
    let (mut discovered, components) = tux_appstream::discover_with_components(&paths::cache_dir());
    let names: HashMap<String, (String, String)> = components
        .iter()
        .map(|c| (c.pkg.clone(), (c.name.clone(), c.summary.clone())))
        .collect();

    let addon_categories = tux_abi::addon_category::load_all_for(BackendKind::Dnf);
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

    let loaded_scripts = tux_abi::script::load_all_for(BackendKind::Dnf);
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
                log::warn!(
                    "script {}: category {:?} does not exist on this system",
                    loaded.script.id,
                    target
                );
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
            .filter(|p| {
                !is_hidden(p)
                    && (scripts.contains_key(p.as_str())
                        || index.get(p).is_some()
                        || index.is_installed(p))
            })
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

// ───────────────────────────── state / answers ─────────────────────────────

#[derive(Default)]
pub struct DnfTaxonomyState {
    pub message: Taxonomy,
    pub index: SyncIndex,
    pub groups: BTreeMap<String, Vec<String>>,
    pub category_packages: HashMap<String, Vec<String>>,
    pub names: HashMap<String, (String, String)>,
    pub scripts: HashMap<String, Package>,
}

impl DnfTaxonomyState {
    pub fn section_entries(&self, kind: TaxonomyKind) -> Vec<TaxonomyEntry> {
        match kind {
            TaxonomyKind::Category => self.message.categories.clone(),
            TaxonomyKind::Group => self.message.groups.clone(),
            TaxonomyKind::Repository => self.message.repositories.clone(),
        }
    }
}

pub fn build_section(kind: TaxonomyKind) -> DnfTaxonomyState {
    match kind {
        TaxonomyKind::Repository => {
            let index = SyncIndex::load();
            let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Dnf);
            let message = Taxonomy {
                repositories: index.repository_entries(&hidden),
                ..Default::default()
            };
            DnfTaxonomyState {
                message,
                index,
                ..Default::default()
            }
        }
        TaxonomyKind::Group => {
            let index = SyncIndex::load();
            let groups = discover_groups();
            let map = groups
                .iter()
                .map(|g| (g.id.clone(), g.members.clone()))
                .collect();
            DnfTaxonomyState {
                message: Taxonomy {
                    groups: group_entries(&groups, &index),
                    ..Default::default()
                },
                index,
                groups: map,
                ..Default::default()
            }
        }
        TaxonomyKind::Category => {
            let index = SyncIndex::load();
            let cat = build_categories(&index);
            DnfTaxonomyState {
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
                ..Default::default()
            }
        }
    }
}

pub fn build() -> DnfTaxonomyState {
    let index = SyncIndex::load();
    let groups = discover_groups();
    let group_map = groups
        .iter()
        .map(|g| (g.id.clone(), g.members.clone()))
        .collect();
    let categories = build_categories(&index);
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Dnf);
    let message = Taxonomy {
        repositories: index.repository_entries(&hidden),
        groups: group_entries(&groups, &index),
        categories: categories.entries,
        raw_categories: categories.raw,
        category_source: categories.source,
    };
    DnfTaxonomyState {
        message,
        index,
        groups: group_map,
        category_packages: categories.packages,
        names: categories.names,
        scripts: categories.scripts,
    }
}

pub fn display_name(p: &Package) -> &str {
    if p.title.is_empty() {
        &p.name
    } else {
        &p.title
    }
}

pub fn sort_by_display(list: &mut [Package]) {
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

/// The complete list of one repo / group / category as [`TaxonomyPackages`].
pub fn packages_for_list(
    state: &DnfTaxonomyState,
    kind: TaxonomyKind,
    id: &str,
) -> TaxonomyPackages {
    let hidden = tux_abi::hidden::HiddenPackages::load_for(BackendKind::Dnf);
    let list: Vec<Package> = match kind {
        TaxonomyKind::Repository => state.index.repo_packages(id, &hidden),
        TaxonomyKind::Group => state
            .groups
            .get(id)
            .map(|members| {
                members
                    .iter()
                    .filter(|m| !hidden.is_hidden(m))
                    .map(|m| state.index.package(m))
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
        _ => id.to_string(),
    };
    TaxonomyPackages {
        kind,
        id: id.to_string(),
        title,
        subtitle: counts(list.len(), installed),
        packages: list,
    }
}

/// The complete list of one repo / group / category as a bus [`Message`].
pub fn packages_for(state: &DnfTaxonomyState, kind: TaxonomyKind, id: &str) -> Message {
    let res = packages_for_list(state, kind, id);
    Message::TaxonomyPackagesReady {
        kind: res.kind,
        id: res.id,
        title: res.title,
        subtitle: res.subtitle,
        packages: res.packages,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_ini_parsing() {
        let text = "\
[fedora]
name=Fedora $releasever - $basearch
#baseurl=http://example.invalid
metalink=https://mirrors.fedoraproject.org/metalink?repo=fedora-$releasever&arch=$basearch
enabled=1

[third-party]
name=Third Party
baseurl=https://packages.example.org/repo
enabled=1

[disabled]
name=Disabled
baseurl=https://example.org/disabled
enabled=0
";
        let repos = parse_repo_text(text);
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].id, "fedora");
        assert!(repos[0].official);
        assert_eq!(repos[1].id, "third-party");
        assert!(!repos[1].official);
    }

    #[test]
    fn group_list_and_info_parsing() {
        let list = "\
Available Groups:
   Development Tools (development-tools)
   Container Management (container-tools)
Available Environment Groups:
   Fedora Workstation (workstation-product-environment)
";
        let refs = parse_group_list(list);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].id, "development-tools");
        assert_eq!(refs[0].title, "Development Tools");
        assert_eq!(refs[1].id, "container-tools");

        let info = "\
Group: Development Tools
 Group-Id: development-tools
 Description: A basic development environment.
 Mandatory Packages:
   binutils
   gcc
   make
 Default Packages:
   git.x86_64
 Optional Packages:
   valgrind
";
        assert_eq!(
            parse_group_info(info),
            ["binutils", "gcc", "make", "git", "valgrind"]
        );
    }

    #[test]
    fn families_use_whole_words() {
        let groups = ["development-tools", "development-libs", "container-tools"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let cfg = FamilyConfig::default();
        let entries = build_entries(&groups, &cfg);
        assert!(entries
            .iter()
            .any(|e| matches!(e, Entry::Family { key, .. } if key == "development")));
        assert!(entries
            .iter()
            .any(|e| matches!(e, Entry::Single(n) if n == "container-tools")));
    }

    #[test]
    fn parses_dnf5_group_list_and_info() {
        let list = "\
Updating and loading repositories:
Repositories loaded.
ID                        Name                         Installed
admin-tools               Administration Tools                no
c-development             C Development Tools and Libraries  yes
";
        let refs = parse_group_list(list);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].id, "admin-tools");
        assert_eq!(refs[0].title, "Administration Tools");
        assert_eq!(refs[1].id, "c-development");
        assert_eq!(refs[1].title, "C Development Tools and Libraries");

        let info = "\
Id                   : c-development
Name                 : C Development Tools and Libraries
Description          : These tools include core development tools.
Installed            : yes
Mandatory packages   : gcc
                     : make
Default packages     : gdb.x86_64
Optional packages    : valgrind
";
        assert_eq!(
            parse_group_info(info),
            ["gcc", "make", "gdb", "valgrind"]
        );
    }
}
