//! Add-on **repositories** (since 1.5.0): data-driven groups of add-on
//! packages, the add-on counterpart of a package repository.
//!
//! A repository is a folder below `<data root>/addon-repos/` (shipped, for
//! example `data/pacman/addon-repos/ahmed-x86/`) or
//! `~/.config/tux-store/addon-repos/` (the user's). The folder name is the id;
//! it holds a JSON file of the same name and, optionally, its picture:
//!
//! ```text
//! data/pacman/addon-repos/ahmed-x86/
//! ├── ahmed-x86.json
//! └── ahmed-x86.png
//! ```
//!
//! ```json
//! {
//!   "schema": 1,
//!   "id": "ahmed-x86",
//!   "title": "Ahmed X86",
//!   "description": "Apps and add-ons published by ahmed-x86.",
//!   "icon": { "file": "ahmed-x86.png" }
//! }
//! ```
//!
//! An add-on package joins a repository with its own `repo` key
//! (`"repo": "ahmed-x86"`), so membership lives in each add-on, never in a
//! central package list. The repository rows are appended to the side menu's
//! **Repositories** section with the taxonomy id `addon-repo:<id>`; opening one
//! lists its add-on packages. See `DOCS/ADDON_REPOS.md`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tux_abi::backend::BackendKind;
use tux_abi::script::{is_valid_icon_file_name, is_valid_icon_url, IconSource};
use tux_abi::{paths, Package, TaxonomyEntry};

/// Most repositories the store reads (a runaway folder is ignored).
pub const MAX_REPOS: usize = 100;
/// Longest accepted `id` (it is also part of an icon cache key).
pub const MAX_ID: usize = 64;
/// Prefix of a repository's id in the taxonomy (`addon-repo:ahmed-x86`).
pub const TAXONOMY_PREFIX: &str = "addon-repo:";
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_TEXT: usize = 2000;

/// Where a repository's thumbnail comes from. Exactly one field is set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoIcon {
    /// A `.svg` / `.png` / `.ico` file **in the repository's folder**.
    #[serde(default)]
    pub file: Option<String>,
    /// A plain `https://` link, downloaded once and cached.
    #[serde(default)]
    pub url: Option<String>,
    /// A Flathub app id (`org.gnome.Builder`) or a flathub.org link.
    #[serde(default)]
    pub flathub: Option<String>,
}

impl RepoIcon {
    /// The sources in the order the thumbnail module tries them.
    pub fn sources(&self) -> Vec<IconSource> {
        if let Some(f) = self.file.clone() {
            return vec![IconSource { file: Some(f), theme: None, url: None }];
        }
        if let Some(u) = self.url.clone() {
            return vec![IconSource { file: None, theme: None, url: Some(u) }];
        }
        if let Some(id) = self.flathub.as_deref().and_then(tux_abi::remote::flathub_icon_url) {
            return vec![IconSource { file: None, theme: None, url: Some(id) }];
        }
        Vec::new()
    }

    fn validate(&self) -> Result<(), String> {
        let set = [self.file.is_some(), self.url.is_some(), self.flathub.is_some()]
            .iter()
            .filter(|b| **b)
            .count();
        if set != 1 {
            return Err("icon needs exactly one of file / url / flathub".into());
        }
        if self.file.as_deref().is_some_and(|f| !is_valid_icon_file_name(f)) {
            return Err(
                "icon file must be a bare .svg/.png/.ico file name in the repository's folder"
                    .into(),
            );
        }
        if self.url.as_deref().is_some_and(|u| !is_valid_icon_url(u)) {
            return Err("icon url must be a plain https:// link".into());
        }
        if self
            .flathub
            .as_deref()
            .is_some_and(|f| tux_abi::remote::flathub_icon_url(f).is_none())
        {
            return Err(
                "icon flathub must be an app id like org.gnome.Builder or a flathub.org link"
                    .into(),
            );
        }
        Ok(())
    }
}

/// One add-on repository, as written in `<folder>/<folder>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddonRepo {
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// The folder name and the word add-ons use in `repo`.
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// The repository row's picture. Without one the first letter is shown.
    #[serde(default)]
    pub icon: Option<RepoIcon>,
    /// Which package managers this repository applies to. Missing = pacman.
    #[serde(default)]
    pub package_manager: tux_abi::PackageManagers,
}

fn default_schema() -> u32 {
    1
}

impl AddonRepo {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != 1 {
            return Err(format!("unsupported schema {} (supported: 1)", self.schema));
        }
        if !is_valid_repo_id(&self.id) {
            return Err(format!(
                "invalid id {:?} (lowercase letters, digits, - _ . + only)",
                self.id
            ));
        }
        let title = self.title.trim();
        if title.is_empty() || self.title.len() > 80 {
            return Err("title must be 1..=80 characters".into());
        }
        if self.description.len() > MAX_TEXT {
            return Err("description is too long".into());
        }
        self.package_manager.validate()?;
        if let Some(icon) = &self.icon {
            icon.validate()?;
        }
        Ok(())
    }
}

/// A repository that was read and validated, plus where it came from.
#[derive(Debug, Clone)]
pub struct LoadedRepo {
    pub repo: AddonRepo,
    /// The JSON's path (its folder holds the `file` icons).
    pub path: PathBuf,
}

impl LoadedRepo {
    /// The folder holding the JSON (and its `file` pictures).
    pub fn dir(&self) -> Option<&Path> {
        self.path.parent()
    }
}

/// A repository id is the folder name: lowercase letters, digits and
/// `- _ . +` only (the same rule as an add-on id).
pub fn is_valid_repo_id(id: &str) -> bool {
    tux_abi::script::is_valid_repo_name(id)
}

/// Cache key of a repository's thumbnail (`addon-repo-<id>`). It passes
/// `is_valid_package_name`, so the UI may request it like any package icon.
pub fn repo_icon_key(id: &str) -> String {
    format!("addon-repo-{id}")
}

/// The id a repository row has in the taxonomy (`addon-repo:<id>`).
pub fn taxonomy_id(id: &str) -> String {
    format!("{TAXONOMY_PREFIX}{id}")
}

/// The repository id inside a taxonomy id (`addon-repo:ahmed-x86` →
/// `ahmed-x86`), or `None` when it is an ordinary package repository.
pub fn strip_taxonomy_id(id: &str) -> Option<&str> {
    id.strip_prefix(TAXONOMY_PREFIX).filter(|s| !s.is_empty())
}

/// Read every repository in one directory. A folder is read when it holds
/// `<folder>.json` (or exactly one `.json`); anything invalid is logged and
/// skipped so one broken repository never hides the others.
pub fn load_dir(dir: &Path) -> Vec<LoadedRepo> {
    let mut folders: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    folders.sort();
    let mut out = Vec::new();
    for folder in folders {
        let Some(name) = folder.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let path = if folder.join(format!("{name}.json")).is_file() {
            folder.join(format!("{name}.json"))
        } else {
            let mut jsons: Vec<PathBuf> = fs::read_dir(&folder)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|e| e == "json"))
                        .collect()
                })
                .unwrap_or_default();
            jsons.sort();
            match jsons.as_slice() {
                [only] => only.clone(),
                _ => {
                    log::warn!(
                        "add-on repo {:?}: expected {name}.json or exactly one .json",
                        folder
                    );
                    continue;
                }
            }
        };
        match load_file(&path) {
            Ok(repo) => {
                if repo.id != name {
                    log::warn!(
                        "add-on repo {}: id {:?} must match the folder name {:?}",
                        path.display(),
                        repo.id,
                        name
                    );
                    continue;
                }
                out.push(LoadedRepo { repo, path });
            }
            Err(e) => log::warn!("add-on repo {}: {e}", path.display()),
        }
        if out.len() >= MAX_REPOS {
            log::warn!(
                "add-on repos under {}: only the first {MAX_REPOS} are read",
                dir.display()
            );
            break;
        }
    }
    out
}

fn load_file(path: &Path) -> Result<AddonRepo, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("file is larger than {} KiB", MAX_FILE_BYTES / 1024));
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let repo: AddonRepo = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    repo.validate()?;
    Ok(repo)
}

/// Shipped repositories first, then the user's. The first repository with a
/// given id wins, so a user folder can add a repository but never replace a
/// shipped one.
pub fn load_all() -> Vec<LoadedRepo> {
    load_all_for(BackendKind::Pacman)
}

/// Like [`load_all`], filtered by backend.
pub fn load_all_for(kind: BackendKind) -> Vec<LoadedRepo> {
    let mut all = load_dir(&paths::for_backend(&paths::system_addon_repos_dir(), kind));
    all.extend(load_dir(&paths::user_addon_repos_dir()));
    let mut seen = std::collections::HashSet::new();
    all.retain(|l| {
        let fresh = seen.insert(l.repo.id.clone());
        if !fresh {
            log::warn!(
                "add-on repo {}: duplicate id {:?} ignored",
                l.path.display(),
                l.repo.id
            );
        }
        fresh
    });
    all.retain(|l| l.repo.package_manager.supports(kind));
    all
}

/// The repositories of one backend with their member add-ons already grouped.
///
/// Built once per side-menu discovery; [`entries`](Self::entries) turns it into
/// the rows of the **Repositories** section and [`packages`](Self::packages)
/// answers the list behind one of them.
#[derive(Debug, Clone, Default)]
pub struct AddonRepoIndex {
    pub repos: Vec<LoadedRepo>,
    members: HashMap<String, Vec<Package>>,
}

impl AddonRepoIndex {
    pub fn load_for(kind: BackendKind) -> Self {
        let repos = load_all_for(kind);
        let scripts = tux_abi::script::load_all_for(kind);
        let hidden = tux_abi::hidden::HiddenPackages::load_for(kind);
        let index = Self::from_parts(repos, &scripts, &hidden);
        for repo in index.members.keys() {
            if !index.repos.iter().any(|l| &l.repo.id == repo) {
                log::warn!("add-on packages name unknown repository {repo:?}");
            }
        }
        index
    }

    fn from_parts(
        repos: Vec<LoadedRepo>,
        scripts: &[tux_abi::script::LoadedScript],
        hidden: &tux_abi::hidden::HiddenPackages,
    ) -> Self {
        let mut members: HashMap<String, Vec<Package>> = HashMap::new();
        for loaded in scripts {
            let script = &loaded.script;
            if script.repo.is_empty() {
                continue;
            }
            let pkg = script.package();
            if hidden.is_hidden(&pkg.name)
                || (!pkg.title.is_empty() && hidden.is_hidden(&pkg.title))
            {
                continue;
            }
            members.entry(script.repo.clone()).or_default().push(pkg);
        }
        for list in members.values_mut() {
            list.sort_by(|a, b| {
                b.installed.cmp(&a.installed).then_with(|| {
                    let an = if a.title.is_empty() { &a.name } else { &a.title };
                    let bn = if b.title.is_empty() { &b.name } else { &b.title };
                    an.to_lowercase().cmp(&bn.to_lowercase())
                })
            });
        }
        Self { repos, members }
    }

    /// The rows to put in the **Repositories** section. A declared repository
    /// is always listed (even with no add-ons yet), like a package repository.
    pub fn entries(&self) -> Vec<TaxonomyEntry> {
        self.repos
            .iter()
            .map(|l| {
                let repo = &l.repo;
                let list = self.members.get(&repo.id).map(Vec::as_slice).unwrap_or(&[]);
                let installed = list.iter().filter(|p| p.installed).count();
                TaxonomyEntry {
                    id: taxonomy_id(&repo.id),
                    title: repo.title.clone(),
                    subtitle: counts(list.len(), installed),
                    badge: "Add-on repository".into(),
                    packages: list.len(),
                    installed,
                    icon: repo_icon_key(&repo.id),
                    ..Default::default()
                }
            })
            .collect()
    }

    /// The add-ons of a repository, for a taxonomy id (`addon-repo:<id>`) or a
    /// bare repository id. `None` when no such repository exists, so callers
    /// can fall back to an ordinary package repository.
    pub fn packages(&self, id: &str) -> Option<Vec<Package>> {
        let id = strip_taxonomy_id(id).unwrap_or(id);
        self.repos
            .iter()
            .any(|l| l.repo.id == id)
            .then(|| self.members.get(id).cloned().unwrap_or_default())
    }

    /// The display title of a repository id, when it exists.
    pub fn title(&self, id: &str) -> Option<String> {
        let id = strip_taxonomy_id(id).unwrap_or(id);
        self.repos
            .iter()
            .find(|l| l.repo.id == id)
            .map(|l| l.repo.title.clone())
    }
}

/// The "N packages · M installed" line used by taxonomy rows.
pub fn counts(packages: usize, installed: usize) -> String {
    let p = if packages == 1 { "package" } else { "packages" };
    format!("{packages} {p} · {installed} installed")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> AddonRepo {
        serde_json::from_str(
            r#"{"id":"ahmed-x86","title":"Ahmed X86","description":"Add-ons by ahmed-x86",
                "icon":{"file":"ahmed-x86.png"}}"#,
        )
        .unwrap()
    }

    fn loaded(id: &str) -> LoadedRepo {
        LoadedRepo {
            repo: AddonRepo {
                id: id.into(),
                title: id.into(),
                ..sample()
            },
            path: PathBuf::from(format!("/tmp/addon-repos/{id}/{id}.json")),
        }
    }

    fn script(id: &str, repo: &str) -> tux_abi::script::LoadedScript {
        let json = format!(
            r#"{{"schema":2,"id":"{id}","title":"{id}","repo":"{repo}","start":"a",
                 "steps":{{"a":{{"type":"finish","title":"Done"}}}}}}"#
        );
        tux_abi::script::LoadedScript {
            script: serde_json::from_str(&json).unwrap(),
            origin: tux_abi::script::Origin::System,
            path: PathBuf::from(format!("/tmp/scripts/{id}.json")),
        }
    }

    #[test]
    fn valid_repo_loads() {
        let r = sample();
        r.validate().unwrap();
        assert_eq!(r.schema, 1);
        assert_eq!(r.icon.as_ref().unwrap().sources()[0].file.as_deref(), Some("ahmed-x86.png"));
    }

    #[test]
    fn icon_needs_exactly_one_source() {
        let mut r = sample();
        r.icon = Some(RepoIcon {
            file: Some("x.svg".into()),
            url: Some("https://a/b.png".into()),
            flathub: None,
        });
        assert!(r.validate().is_err());
        r.icon = Some(RepoIcon::default());
        assert!(r.validate().is_err());
    }

    #[test]
    fn ids_are_folder_safe() {
        assert!(is_valid_repo_id("ahmed-x86"));
        assert!(is_valid_repo_id("craft-2"));
        assert!(!is_valid_repo_id("Ahmed-X86"));
        assert!(!is_valid_repo_id("../etc"));
        assert!(!is_valid_repo_id(""));
        assert!(tux_abi::text::is_valid_package_name(&repo_icon_key("ahmed-x86")));
    }

    #[test]
    fn taxonomy_ids_roundtrip() {
        assert_eq!(taxonomy_id("ahmed-x86"), "addon-repo:ahmed-x86");
        assert_eq!(strip_taxonomy_id("addon-repo:ahmed-x86"), Some("ahmed-x86"));
        assert_eq!(strip_taxonomy_id("core"), None);
        assert_eq!(strip_taxonomy_id("addon-repo:"), None);
    }

    #[test]
    fn members_are_grouped_sorted_and_filtered() {
        let repos = vec![loaded("ahmed-x86")];
        let scripts = vec![
            script("nazra-id-1", "ahmed-x86"),
            script("crabdisk-id-1", "ahmed-x86"),
            script("other-id-1", "other"),
            script("loose-id-1", ""),
        ];
        let hidden = tux_abi::hidden::HiddenPackages::default();
        let index = AddonRepoIndex::from_parts(repos, &scripts, &hidden);

        let all = index.packages("addon-repo:ahmed-x86").unwrap();
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["crabdisk-id-1", "nazra-id-1"]);
        assert_eq!(index.packages("ahmed-x86").unwrap().len(), 2);
        assert!(index.packages("other").is_none());
        assert!(index.packages("core").is_none());
        assert_eq!(index.title("addon-repo:ahmed-x86").as_deref(), Some("ahmed-x86"));

        let entries = index.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "addon-repo:ahmed-x86");
        assert_eq!(entries[0].packages, 2);
        assert_eq!(entries[0].icon, "addon-repo-ahmed-x86");
        assert_eq!(entries[0].badge, "Add-on repository");
    }

    #[test]
    fn shipped_repos_are_valid() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../");
        let dir = base.join("data/pacman/addon-repos");
        if !dir.is_dir() {
            return;
        }
        let folders = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().is_dir()).count();
        let found = load_dir(&dir);
        assert_eq!(found.len(), folders, "a shipped add-on repo failed to validate (see warnings)");
        for l in &found {
            if let Some(icon) = &l.repo.icon {
                if let Some(f) = &icon.file {
                    let p = l.dir().unwrap().join(f);
                    assert!(p.is_file(), "missing icon {}", p.display());
                }
            }
        }
    }

    #[test]
    fn shipped_index_groups_the_ahmed_x86_addons() {
        // The same repository exists in all three data trees, and each
        // backend only sees the add-on variant written for it.
        for (kind, expected) in [
            (BackendKind::Pacman, "crabdisk-id-1"),
            (BackendKind::Apt, "crabdisk-apt-id-1"),
            (BackendKind::Dnf, "crabdisk-dnf-id-1"),
        ] {
            let index = AddonRepoIndex::load_for(kind);
            if !index.repos.iter().any(|l| l.repo.id == "ahmed-x86") {
                continue; // running without the shipped data tree
            }
            let names: Vec<String> = index
                .packages("addon-repo:ahmed-x86")
                .unwrap()
                .into_iter()
                .map(|p| p.name)
                .collect();
            assert!(names.iter().any(|n| n == expected), "{kind:?}: {names:?}");
            assert!(names.iter().any(|n| n.starts_with("nazra")), "{kind:?}: {names:?}");
            assert!(index.entries().iter().any(|e| e.id == "addon-repo:ahmed-x86"));
        }
    }
}
