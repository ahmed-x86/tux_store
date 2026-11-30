//! The side menu's data: repositories, groups and categories, joined with
//! pacman's sync database so every row carries real counts.
//!
//! Nothing is hardcoded here: repositories come from `pacman.conf`, groups from
//! `pacman -Sg` ∪ `pacman -Qg`, categories from the AppStream catalogs and the
//! system category tree (`libappstream`). See `DOCS/TAXONOMY.md`.

use std::collections::{BTreeMap, HashMap};
use tux_abi::{paths, Message, Package, Taxonomy, TaxonomyEntry, TaxonomyKind};
use tux_pacman::taxonomy::{self, SyncIndex};

/// Everything the side menu needs, discovered once and kept until the system
/// changes (install/remove, engine switch). A section built on its own leaves
/// the fields of the other sections empty.
#[derive(Default)]
pub struct TaxonomyState {
    pub message: Taxonomy,
    pub index: SyncIndex,
    pub groups: BTreeMap<String, Vec<String>>,
    pub category_packages: HashMap<String, Vec<String>>,
    /// pkgname → (AppStream display name, summary)
    pub names: HashMap<String, (String, String)>,
    /// Add-on package id → the package row shown in category lists.
    pub scripts: HashMap<String, Package>,
}

/// Discover only the section the user just opened. This is what keeps the
/// Categories page from paying for groups / repositories (and the other way
/// around): no page cost is paid until it is on screen.
pub fn build_section(kind: TaxonomyKind) -> TaxonomyState {
    match kind {
        TaxonomyKind::Repository => {
            let index = SyncIndex::load();
            let message = Taxonomy {
                repositories: index.repository_entries(),
                ..Default::default()
            };
            TaxonomyState {
                message,
                index,
                ..Default::default()
            }
        }
        TaxonomyKind::Group => {
            let index = SyncIndex::load();
            let (groups, entries) = build_groups(&index);
            TaxonomyState {
                message: Taxonomy {
                    groups: entries,
                    ..Default::default()
                },
                index,
                groups,
                ..Default::default()
            }
        }
        TaxonomyKind::Category => {
            let index = SyncIndex::load();
            let cat = build_categories(&index);
            let message = Taxonomy {
                categories: cat.entries,
                raw_categories: cat.raw,
                category_source: cat.source,
                ..Default::default()
            };
            TaxonomyState {
                message,
                index,
                category_packages: cat.packages,
                names: cat.names,
                scripts: cat.scripts,
                ..Default::default()
            }
        }
    }
}

/// Discover every section at once (`--dump-taxonomy` and callers that really
/// need the whole side menu). The UI asks for one section at a time.
pub fn build() -> TaxonomyState {
    let index = SyncIndex::load();
    let (groups, group_entries) = build_groups(&index);
    let categories = build_categories(&index);
    let message = Taxonomy {
        repositories: index.repository_entries(),
        groups: group_entries,
        categories: categories.entries,
        raw_categories: categories.raw,
        category_source: categories.source,
    };
    TaxonomyState {
        message,
        index,
        groups,
        category_packages: categories.packages,
        names: categories.names,
        scripts: categories.scripts,
    }
}

/// Groups: sync databases UNION installed packages (local/AUR-only groups).
fn build_groups(index: &SyncIndex) -> (BTreeMap<String, Vec<String>>, Vec<TaxonomyEntry>) {
    let group_list = taxonomy::discover_groups();
    let groups: BTreeMap<String, Vec<String>> = group_list
        .iter()
        .map(|g| (g.name.clone(), g.members.clone()))
        .collect();
    let entries = taxonomy::group_entries(&group_list, index);
    (groups, entries)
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

/// Categories: AppStream catalogs joined with the system category tree.
fn build_categories(index: &SyncIndex) -> Categories {
    let (mut discovered, components) = tux_appstream::discover_with_components(&paths::cache_dir());
    let names: HashMap<String, (String, String)> = components
        .iter()
        .map(|c| (c.pkg.clone(), (c.name.clone(), c.summary.clone())))
        .collect();

    let is_pkg_hidden = |p: &str| {
        if tux_abi::hidden::is_hidden(p) {
            return true;
        }
        if let Some((name, _)) = names.get(p) {
            if tux_abi::hidden::is_hidden(name) {
                return true;
            }
        }
        false
    };

    // Add-on packages are not in AppStream: their JSON says which categories
    // they belong to. Custom add-on categories (`data/addon_categories/…`) are
    // store rows rather than AppStream ones; they come first, and their ids are
    // prefixed with `addon:` so they can never collide with an AppStream id.
    let addon_categories = tux_abi::addon_category::load_all_for(tux_backend::detect().kind);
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

    let loaded_scripts = tux_abi::script::load_all_for(tux_backend::detect().kind);
    let scripts: HashMap<String, Package> = loaded_scripts
        .iter()
        .map(|l| (l.script.id.clone(), l.script.package()))
        .collect();
    for loaded in &loaded_scripts {
        let Some(pkg) = scripts.get(&loaded.script.id) else {
            continue;
        };
        if is_pkg_hidden(&pkg.name)
            || (!pkg.title.is_empty() && tux_abi::hidden::is_hidden(&pkg.title))
        {
            continue;
        }
        for target in loaded.script.category_list() {
            let Some(index) = find_bucket(&discovered.buckets, &addon_categories, &target) else {
                log::warn!(
                    "script {}: category {:?} does not exist on this system",
                    loaded.script.id,
                    target
                );
                continue;
            };
            let bucket = &mut discovered.buckets[index];
            if !bucket.packages.iter().any(|p| p == &pkg.name) {
                bucket.packages.push(pkg.name.clone());
            }
        }
    }

    let mut category_packages: HashMap<String, Vec<String>> = HashMap::new();
    let mut categories = Vec::new();
    for bucket in &discovered.buckets {
        // A stale catalog may list packages that no longer exist: join with
        // pacman. Add-on packages (scripts) are known without that join.
        let pkgs: Vec<String> = bucket
            .packages
            .iter()
            .filter(|p| {
                !is_pkg_hidden(p)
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
            subtitle: taxonomy::counts(pkgs.len(), installed),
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

/// AppStream ids and titles both work, in any case; spaces, `&`, `_`, `-`
/// and `/` are ignored so `Audio & Video`, `audio-video` and
/// `raw:AudioVideo` all name the same category.
fn category_matches(id: &str, title: &str, target: &str) -> bool {
    let id = id.strip_prefix("raw:").unwrap_or(id);
    let target = target.trim();
    !target.is_empty()
        && (id.eq_ignore_ascii_case(target)
            || title.eq_ignore_ascii_case(target)
            || category_key(id) == category_key(target)
            || category_key(title) == category_key(target))
}

/// Does a custom add-on category answer this name? Its folder id or its title,
/// compared exactly like an AppStream category.
fn custom_category_matches(loaded: &tux_abi::addon_category::LoadedCategory, target: &str) -> bool {
    let c = &loaded.category;
    let target = target.trim();
    !target.is_empty()
        && (c.id.eq_ignore_ascii_case(target)
            || c.title.eq_ignore_ascii_case(target)
            || category_key(&c.id) == category_key(target)
            || category_key(&c.title) == category_key(target))
}

/// The bucket a script's `category` / `categories` entry points at.
///
/// The first `addon_categories.len()` buckets are the custom ones in the same
/// order; a custom category wins over an AppStream category of the same name,
/// then the AppStream id or title is matched.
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

fn category_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn display_name(p: &Package) -> &str {
    if p.title.is_empty() {
        &p.name
    } else {
        &p.title
    }
}

/// Installed first, then A-Z by display name, case-insensitive.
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

/// The complete list of one repo / group / category (installed or not).
pub fn packages_for(state: &TaxonomyState, kind: TaxonomyKind, id: &str) -> Message {
    let list: Vec<Package> = match kind {
        TaxonomyKind::Repository => state.index.repo_packages(id),
        TaxonomyKind::Group => state
            .groups
            .get(id)
            .map(|members| {
                members
                    .iter()
                    .filter(|m| !tux_abi::hidden::is_hidden(m))
                    .map(|m| state.index.package(m))
                    .collect()
            })
            .unwrap_or_default(),
        TaxonomyKind::Category => state
            .category_packages
            .get(id)
            .map(|pkgs| {
                pkgs.iter()
                    .filter(|p| !tux_abi::hidden::is_hidden(p))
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

    let mut list = tux_abi::hidden::filter_packages(list);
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
    Message::TaxonomyPackagesReady {
        kind,
        id: id.to_string(),
        title,
        subtitle: taxonomy::counts(list.len(), installed),
        packages: list,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_match_ids_and_titles() {
        assert!(category_matches(
            "audio-video",
            "Audio & Video",
            "audio-video"
        ));
        assert!(category_matches(
            "audio-video",
            "Audio & Video",
            "Audio & Video"
        ));
        assert!(category_matches(
            "audio-video",
            "Audio & Video",
            "Audio Video"
        ));
        assert!(category_matches(
            "raw:AudioVideo",
            "Audio Video",
            "audio-video"
        ));
        assert!(category_matches(
            "communication",
            "Communication & News",
            "communication"
        ));
        assert!(category_matches(
            "developer-tools",
            "Developer Tools",
            "developer-tools"
        ));
        assert!(!category_matches("audio-video", "Audio & Video", "games"));
        assert!(!category_matches("audio-video", "Audio & Video", ""));
    }

    #[test]
    fn custom_categories_are_matched_before_appstream_ones() {
        let custom = tux_abi::addon_category::AddonCategory {
            schema: 1,
            id: "artcraft".into(),
            title: "ArtCraft".into(),
            description: String::new(),
            icon: None,
            package_manager: tux_abi::PackageManagers::default(),
        };
        let loaded = tux_abi::addon_category::LoadedCategory {
            category: custom,
            path: std::path::PathBuf::from("/tmp/artcraft/artcraft.json"),
        };
        assert!(custom_category_matches(&loaded, "artcraft"));
        assert!(custom_category_matches(&loaded, "ArtCraft"));
        assert!(custom_category_matches(&loaded, "ART CRAFT"));
        assert!(!custom_category_matches(&loaded, "graphics"));

        let bucket = |id: &str, title: &str| tux_appstream::Bucket {
            id: id.into(),
            title: title.into(),
            ..Default::default()
        };
        let buckets = vec![
            bucket("addon:artcraft", "ArtCraft"),
            bucket("graphics", "Graphics & Photography"),
            bucket("games", "Games"),
        ];
        assert_eq!(
            find_bucket(&buckets, &[loaded.clone()], "artcraft"),
            Some(0)
        );
        assert_eq!(find_bucket(&buckets, &[loaded], "graphics"), Some(1));

        // Without custom categories the buckets are the AppStream ones only.
        let appstream = vec![
            bucket("graphics", "Graphics & Photography"),
            bucket("games", "Games"),
        ];
        assert_eq!(
            find_bucket(&appstream, &[], "Graphics & Photography"),
            Some(0)
        );
        assert_eq!(find_bucket(&appstream, &[], "artcraft"), None);
    }

    #[test]
    fn hidden_packages_filtered_from_taxonomy() {
        assert!(tux_abi::hidden::is_hidden("xiphos"));
        assert!(tux_abi::hidden::is_hidden("Xiphos"));
        assert!(tux_abi::hidden::is_hidden("bibletime"));
        assert!(tux_abi::hidden::is_hidden("BibleTime"));

        let state = build();
        for cat in &state.message.categories {
            if let Some(pkgs) = state.category_packages.get(&cat.id) {
                for p in pkgs {
                    assert!(
                        !tux_abi::hidden::is_hidden(p),
                        "Category {} contains hidden pkg {}",
                        cat.id,
                        p
                    );
                }
            }
        }

        for (grp_name, members) in &state.groups {
            for m in members {
                assert!(
                    !tux_abi::hidden::is_hidden(m),
                    "Group {} contains hidden pkg {}",
                    grp_name,
                    m
                );
            }
        }

        let repo_msg = packages_for(&state, TaxonomyKind::Repository, "extra");
        if let Message::TaxonomyPackagesReady { packages, .. } = repo_msg {
            for p in &packages {
                assert!(
                    !tux_abi::hidden::is_hidden(&p.name),
                    "Repo extra contains hidden package {}",
                    p.name
                );
            }
        }
    }
}
