//! Engine registry: which *alternative* engines exist for an ecosystem family,
//! and the separate registry of secondary package managers.
//!
//! Two different things live here on purpose (see `DOCS/ENGINE_FAMILIES.md`):
//!
//! * **Families** — engines that are interchangeable ways to manage the *same*
//!   package format (`arch`: Direct pacman / libalpm; `deb`: apt / PackageKit;
//!   `rpm`: dnf / PackageKit). [`family_engine_options`] merges the active
//!   engine's own options with the registered alternatives of its family, and
//!   [`switcher_visible`] is true only when a family has two or more usable
//!   members, so a machine with one choice sees no switcher.
//! * **Secondary package managers** — managers that sit *next to* the primary
//!   one (Flatpak, Snap). They are never mixed into the engine list: see
//!   [`second_package_manager_registry`].

use tux_abi::backend::BackendKind;
use tux_abi::package_engine::{family, EngineOption, PackageEngine};
use tux_abi::second_package_manager::{SecondManagerInfo, SecondPackageManager};

/// One alternative engine that is compiled in. (The primary engines manage
/// their own sub-options through `PackageEngine::available_engines()`.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineEntry {
    pub id: &'static str,
    /// Family it serves; an engine serving several families has one entry each.
    pub family: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Offered in Settings. `false` for scaffolds: an engine that cannot answer
    /// queries yet must not be selectable.
    pub selectable: bool,
    /// The tool is installed on this machine.
    pub present: bool,
}

/// Alternative engines compiled into this build.
pub fn engine_registry() -> Vec<EngineEntry> {
    #[allow(unused_mut)]
    let mut entries: Vec<EngineEntry> = Vec::new();
    #[cfg(feature = "packagekit")]
    {
        use tux_packagekit::{PackageKitEngine, ENGINE_ID};
        for kind in PackageKitEngine::families() {
            let engine = PackageKitEngine::new(kind);
            entries.push(EngineEntry {
                id: ENGINE_ID,
                family: family::of(kind),
                label: "PackageKit",
                description: "Not implemented yet (scaffold).",
                selectable: false,
                present: engine.is_available_on_this_system(),
            });
        }
    }
    entries
}

/// Pure grouping step (unit-tested): `own` + every selectable, present entry of
/// `family` that `own` does not already offer.
pub fn group_options(
    own: Vec<EngineOption>,
    family: &str,
    entries: &[EngineEntry],
) -> Vec<EngineOption> {
    let mut out = own;
    if family.is_empty() {
        return out;
    }
    for e in entries {
        if e.family == family && e.selectable && e.present && !out.iter().any(|o| o.id == e.id) {
            out.push(EngineOption {
                id: e.id.into(),
                label: e.label.into(),
                description: e.description.into(),
                family: e.family.into(),
            });
        }
    }
    out
}

/// The options Settings should offer for the engine that serves `kind`:
/// the engine's own options plus compiled-in alternatives of the same family.
pub fn family_engine_options(kind: BackendKind, own: Vec<EngineOption>) -> Vec<EngineOption> {
    group_options(own, family::of(kind), &engine_registry())
}

/// Show the engine switcher only when some family has two or more members.
pub fn switcher_visible(options: &[EngineOption]) -> bool {
    options
        .iter()
        .any(|a| options.iter().filter(|b| b.family == a.family).count() >= 2)
}

/// Construct an alternative engine by id for `kind` (`None` for ids that are
/// not alternatives, or whose crate is not compiled in).
pub fn build_alternative_engine(id: &str, kind: BackendKind) -> Option<Box<dyn PackageEngine>> {
    let _ = (id, kind);
    #[cfg(feature = "packagekit")]
    if id == tux_packagekit::ENGINE_ID
        && tux_packagekit::PackageKitEngine::families().contains(&kind)
    {
        // The add-on repositories must survive an engine switch, so the
        // alternative is wrapped exactly like the primary engine.
        return Some(Box::new(crate::AddonReposEngine::new(Box::new(
            tux_packagekit::PackageKitEngine::new(kind),
        ))));
    }
    None
}

/// Secondary package managers compiled into this build. Independent of the
/// primary backend: any number can be active at once.
pub fn second_package_manager_registry() -> Vec<Box<dyn SecondPackageManager>> {
    #[allow(unused_mut)]
    let mut managers: Vec<Box<dyn SecondPackageManager>> = Vec::new();
    #[cfg(feature = "second-flatpak")]
    managers.push(Box::new(tux_second_package_manager::FlatpakManager::new()));
    #[cfg(feature = "second-snap")]
    managers.push(Box::new(tux_second_package_manager::SnapManager::new()));
    managers
}

/// Settings summary of every compiled-in secondary package manager.
pub fn second_package_manager_infos() -> Vec<SecondManagerInfo> {
    second_package_manager_registry()
        .iter()
        .map(|m| m.info())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(id: &str, fam: &str) -> EngineOption {
        EngineOption {
            id: id.into(),
            label: id.into(),
            description: String::new(),
            family: fam.into(),
        }
    }

    fn entry(id: &'static str, fam: &'static str, selectable: bool, present: bool) -> EngineEntry {
        EngineEntry {
            id,
            family: fam,
            label: id,
            description: "",
            selectable,
            present,
        }
    }

    #[test]
    fn one_member_means_no_switcher() {
        assert!(!switcher_visible(&[opt("apt", "deb")]));
        assert!(!switcher_visible(&[]));
    }

    #[test]
    fn arch_pair_shows_the_switcher() {
        assert!(switcher_visible(&[
            opt("direct", "arch"),
            opt("libalpm", "arch")
        ]));
    }

    #[test]
    fn only_same_family_members_count() {
        // Two options from different families are not alternatives.
        assert!(!switcher_visible(&[opt("apt", "deb"), opt("dnf", "rpm")]));
    }

    #[test]
    fn selectable_present_alternative_joins_its_family() {
        let entries = [entry("packagekit", "deb", true, true)];
        let out = group_options(vec![opt("apt", "deb")], "deb", &entries);
        assert_eq!(
            out.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
            ["apt", "packagekit"]
        );
        assert!(switcher_visible(&out));
    }

    #[test]
    fn scaffolds_missing_tools_and_other_families_are_not_offered() {
        let entries = [
            entry("packagekit", "deb", false, true), // scaffold: not selectable
            entry("packagekit", "rpm", true, false), // tool not installed
            entry("packagekit", "rpm", true, true),  // wrong family for this call
        ];
        let out = group_options(vec![opt("apt", "deb")], "deb", &entries);
        assert_eq!(out.len(), 1);
        assert!(!switcher_visible(&out));
    }

    #[test]
    fn an_engine_never_duplicates_its_own_option() {
        let entries = [entry("apt", "deb", true, true)];
        assert_eq!(
            group_options(vec![opt("apt", "deb")], "deb", &entries).len(),
            1
        );
    }

    #[test]
    fn unknown_family_gets_no_extras() {
        let entries = [entry("packagekit", "deb", true, true)];
        assert_eq!(group_options(vec![opt("x", "")], "", &entries).len(), 1);
    }

    #[test]
    fn second_package_manager_registry_matches_features() {
        let ids: Vec<_> = second_package_manager_registry()
            .iter()
            .map(|m| m.id())
            .collect();
        assert_eq!(ids.contains(&"flatpak"), cfg!(feature = "second-flatpak"));
        assert_eq!(ids.contains(&"snap"), cfg!(feature = "second-snap"));
    }
}
