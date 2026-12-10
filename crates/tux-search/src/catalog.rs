//! The curated catalog: Home sections (`categories.json`) and add-on /
//! language-pack links (`special_case_packages/*.json`). Pure data, loaded
//! once at start-up.
//!
//! `categories.json` is also the backend's allow-list: a package name that
//! this backend does not describe is silently dropped from every package list.
//! Add-on scripts (`data/scripts/`) are a separate source and are not filtered
//! by this allow-list.

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tux_abi::backend::BackendKind;
use tux_abi::script::LoadedScript;
use tux_abi::{Addon, Package, SpecialCase};

#[derive(Debug, Deserialize)]
struct CategoriesFile {
    sections: Vec<SectionDef>,
    /// Missing = pacman, so old files are unchanged.
    #[serde(default)]
    package_manager: tux_abi::PackageManagers,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SectionDef {
    pub id: String,
    pub title: String,
    pub packages: Vec<String>,
    #[serde(default)]
    pub package_manager: tux_abi::PackageManagers,
}

#[derive(Debug, Deserialize)]
struct SpecialFile {
    package: Option<String>,
    #[serde(default)]
    package_manager: tux_abi::PackageManagers,
    #[serde(default)]
    language_packs: BTreeMap<String, String>,
    #[serde(default)]
    addons: BTreeMap<String, String>,
}

#[derive(Debug)]
struct SpecialDef {
    kind: &'static str,
    items: Vec<Addon>,
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub sections: Vec<SectionDef>,
    specials: HashMap<String, SpecialDef>,
    addon_of: HashMap<String, String>,
    hidden: tux_abi::hidden::HiddenPackages,
    /// Package names this backend describes in its own data folder:
    /// `categories.json`, `special_case_packages/` (parents and their add-ons)
    /// and `hidden_packages.json`. Names are trimmed and lowercased.
    known: HashSet<String>,
    pub scripts: Vec<LoadedScript>,
}

/// A [`Catalog`] that is read from disk the first time something asks for it,
/// not when the module is created. `categories.json`, the special-case files
/// and every add-on script JSON are therefore parsed on the worker thread that
/// serves the first Home/Search request instead of on the host's main thread
/// before the window exists.
pub struct LazyCatalog {
    data_dir: PathBuf,
    backend: BackendKind,
    cell: OnceLock<Catalog>,
}

impl LazyCatalog {
    pub fn new(data_dir: &Path, backend: BackendKind) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            backend,
            cell: OnceLock::new(),
        }
    }

    /// Has the catalog been read yet? (Used by the start-up laziness test.)
    #[cfg(test)]
    pub fn is_loaded(&self) -> bool {
        self.cell.get().is_some()
    }
}

impl Deref for LazyCatalog {
    type Target = Catalog;

    fn deref(&self) -> &Catalog {
        self.cell
            .get_or_init(|| Catalog::load(&self.data_dir, self.backend))
    }
}

impl Catalog {
    pub fn load(data_dir: &Path, backend: BackendKind) -> Self {
        let mut cat = Catalog::default();

        let categories = tux_abi::paths::for_backend(&data_dir.join("categories.json"), backend);
        match fs::read_to_string(&categories)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<CategoriesFile>(&t).map_err(|e| e.to_string()))
        {
            Ok(f) => {
                cat.sections = if f.package_manager.supports(backend) {
                    f.sections.into_iter().filter(|s| s.package_manager.supports(backend)).collect()
                } else {
                    Vec::new()
                };
            }
            Err(e) => log::warn!("{} unusable: {e}", categories.display()),
        }

        let curated: Vec<String> = cat
            .sections
            .iter()
            .flat_map(|s| s.packages.iter())
            .map(|n| n.trim().to_ascii_lowercase())
            .filter(|n| !n.is_empty())
            .collect();
        cat.known.extend(curated);

        let special_dir = tux_abi::paths::for_backend(&data_dir.join("special_case_packages"), backend);
        let mut files: Vec<_> = fs::read_dir(&special_dir)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.sort();

        for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let parsed = fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<SpecialFile>(&t).map_err(|e| e.to_string()));
            let file = match parsed {
                Ok(f) => f,
                Err(e) => {
                    log::warn!("{}: {e}", path.display());
                    continue;
                }
            };
            if !file.package_manager.supports(backend) {
                continue;
            }
            let parent = file.package.clone().unwrap_or_else(|| {
                path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
            });
            // The file itself describes its parent, even when it only carries
            // screenshots or another manifest and no add-on list.
            if !parent.is_empty() {
                cat.known.insert(parent.trim().to_ascii_lowercase());
            }
            let (kind, map) = if !file.language_packs.is_empty() {
                ("Language Packs", file.language_packs)
            } else {
                ("Addons", file.addons)
            };
            if map.is_empty() || parent.is_empty() {
                continue;
            }
            let items: Vec<Addon> = map
                .into_iter()
                .map(|(label, package)| Addon { label, package })
                .collect();
            for it in &items {
                cat.addon_of.insert(it.package.clone(), parent.clone());
                cat.known.insert(it.package.trim().to_ascii_lowercase());
            }
            cat.specials.insert(parent, SpecialDef { kind, items });
        }

        cat.hidden = tux_abi::hidden::HiddenPackages::load_for(backend);
        let hidden_names: Vec<String> = cat.hidden.names().map(str::to_string).collect();
        cat.known.extend(hidden_names);
        cat.scripts = tux_abi::script::load_all_for(backend);

        log::info!(
            "catalog: {} sections, {} packages with add-ons, {} hidden, {} scripts",
            cat.sections.len(),
            cat.specials.len(),
            cat.hidden.len(),
            cat.scripts.len()
        );
        cat
    }

    pub fn is_hidden(&self, name: &str) -> bool {
        self.hidden.is_hidden(name)
    }

    /// Whether this backend's own data folder describes `name`.
    ///
    /// Only this backend's files count: a name found in another backend's
    /// `categories.json` is not known here. Comparison is case-insensitive.
    pub fn is_known(&self, name: &str) -> bool {
        let name = name.trim().to_ascii_lowercase();
        !name.is_empty() && self.known.contains(&name)
    }

    /// Drop packages this backend does not describe. Standalone add-on
    /// scripts (`repo == "script"`) come from `data/scripts`, not from a
    /// package-manager backend, so they stay.
    pub fn filter_known(&self, packages: Vec<Package>) -> Vec<Package> {
        packages
            .into_iter()
            .filter(|p| p.repo == "script" || self.is_known(&p.name))
            .collect()
    }

    /// Drop hidden and unknown packages from a list shown in search / Home /
    /// add-ons / browse pages.
    pub fn filter_visible(&self, packages: Vec<Package>) -> Vec<Package> {
        self.filter_known(self.hidden.filter_packages(packages))
    }

    /// Same for the *Installed* tab. Unknown packages never show; hidden ones
    /// obey `hide_in_installed` exactly as before.
    pub fn filter_installed(&self, packages: Vec<Package>) -> Vec<Package> {
        let packages = self.filter_known(packages);
        if self.hidden.hide_in_installed() {
            self.hidden.filter_packages(packages)
        } else {
            packages
        }
    }

    fn script_package(l: &LoadedScript) -> Package {
        l.script.package()
    }

    /// Scripts whose id, title, description or keywords match `query`.
    /// Comparison folds Arabic letter variants on both sides.
    pub fn scripts_matching(&self, query: &str) -> Vec<Package> {
        let needle = crate::normalize::search_key(query);
        if needle.is_empty() {
            return Vec::new();
        }
        self.filter_visible(
            self.scripts
                .iter()
                .filter(|l| l.script.matches(&needle, crate::normalize::search_key))
                .map(Self::script_package)
                .collect(),
        )
    }

    /// Add-on packages that were installed (they have an install record),
    /// for the *Installed* tab. Records whose script file is gone still show,
    /// so nothing installed can become invisible.
    pub fn installed_addons(&self) -> Vec<Package> {
        let packages = tux_abi::receipt::list()
            .into_iter()
            .filter(|r| r.complete)
            .map(|r| {
                let installed_version = r.installed_version;
                Package {
                    title: if r.title.is_empty() { r.id.clone() } else { r.title.clone() },
                    name: r.id,
                    repo: "script".into(),
                    version: installed_version.clone(),
                    description: String::new(),
                    installed: true,
                    installed_version,
                    update_available: false,
                }
            })
            .collect();
        self.filter_installed(packages)
    }

    /// Scripts for the Home shelf.
    pub fn home_scripts(&self) -> Vec<Package> {
        self.filter_visible(
            self.scripts
                .iter()
                .filter(|l| l.script.show_on_home)
                .map(Self::script_package)
                .collect(),
        )
    }

    /// Every curated package name once, in display order.
    pub fn all_package_names(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.sections
            .iter()
            .flat_map(|s| s.packages.iter())
            .filter(|n| !self.is_hidden(n.as_str()) && seen.insert(n.as_str()))
            .cloned()
            .collect()
    }

    pub fn special_for(&self, name: &str) -> Option<SpecialCase> {
        let own = self.specials.get(name);
        let parent = self.addon_of.get(name);
        if own.is_none() && parent.is_none() {
            return None;
        }
        Some(SpecialCase {
            kind: own.map(|s| s.kind.to_string()).unwrap_or_default(),
            items: own.map(|s| s.items.clone()).unwrap_or_default(),
            addon_for: parent.cloned(),
        })
    }

    pub fn addon_names(&self, parent: &str) -> Vec<String> {
        self.specials
            .get(parent)
            .map(|s| {
                s.items.iter().map(|a| a.package.clone()).filter(|n| !self.is_hidden(n)).collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default backend's data tree (`data/pacman/`). `for_backend` inside
    /// [`Catalog::load`] remaps it onto `data/apt/` or `data/dnf/`.
    fn data() -> std::path::PathBuf {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../");
        for sub in ["data/pacman", "data"] {
            let p = base.join(sub);
            if p.join("categories.json").is_file() {
                return p;
            }
        }
        base.join("data/pacman")
    }

    #[test]
    fn apt_variant_is_loaded_for_apt() {
        let pacman = Catalog::load(&data(), tux_abi::BackendKind::Pacman);
        let apt = Catalog::load(&data(), tux_abi::BackendKind::Apt);
        assert!(!pacman.sections.is_empty());
        assert!(!apt.sections.is_empty());
        let names: Vec<&str> = apt.sections.iter().flat_map(|s| s.packages.iter().map(String::as_str)).collect();
        assert!(names.contains(&"firefox"), "{names:?}");
        assert!(!names.contains(&"base-devel"), "pacman names must not leak into apt shelves");
    }

    #[test]
    fn dnf_variant_is_loaded_for_dnf() {
        let pacman = Catalog::load(&data(), tux_abi::BackendKind::Pacman);
        let dnf = Catalog::load(&data(), tux_abi::BackendKind::Dnf);
        assert!(!pacman.sections.is_empty());
        assert!(!dnf.sections.is_empty());
        let names: Vec<&str> = dnf
            .sections
            .iter()
            .flat_map(|s| s.packages.iter().map(String::as_str))
            .collect();
        assert!(names.contains(&"firefox"), "{names:?}");
        assert!(
            !names.contains(&"base-devel"),
            "pacman names must not leak into dnf shelves"
        );
    }

    #[test]
    fn known_names_are_per_backend() {
        let pacman = Catalog::load(&data(), tux_abi::BackendKind::Pacman);
        let apt = Catalog::load(&data(), tux_abi::BackendKind::Apt);

        assert!(pacman.is_known("firefox"));
        assert!(pacman.is_known("xiphos"), "hidden names stay known");
        assert!(
            pacman.is_known("firefox-i18n-ar"),
            "special-case add-ons belong to their parent backend"
        );
        assert!(!pacman.is_known("definitely-not-curated"));
        assert!(
            !pacman.is_known("firefox-locale-ar"),
            "apt add-ons must not leak into pacman"
        );

        assert!(apt.is_known("firefox"));
        assert!(apt.is_known("firefox-locale-ar"));
        assert!(
            apt.is_known("kodi"),
            "a special_case file describes its parent even without add-ons"
        );
        assert!(!apt.is_known("base-devel"));
        assert!(!apt.is_known("firefox-i18n-ar"));
    }

    #[test]
    fn unknown_packages_are_filtered_but_scripts_stay() {
        let catalog = Catalog::load(&data(), tux_abi::BackendKind::Pacman);
        let packages = vec![
            Package {
                name: "firefox".into(),
                repo: "extra".into(),
                ..Default::default()
            },
            Package {
                name: "definitely-not-curated".into(),
                repo: "extra".into(),
                ..Default::default()
            },
            Package {
                name: "my-addon".into(),
                repo: "script".into(),
                ..Default::default()
            },
        ];

        let visible = catalog.filter_visible(packages);
        let names: Vec<&str> = visible.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["firefox", "my-addon"]);
    }
}
