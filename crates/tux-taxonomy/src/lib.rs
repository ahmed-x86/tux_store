//! The side menu's data: repositories, groups and categories, joined with
//! pacman's sync database so every row carries real counts.
//!
//! Re-exports [`tux_pacman::taxonomy_state`] so `tux-pacman` owns its full
//! `PackageEngine` taxonomy without any circular dependency on `tux-backend`.

pub use tux_pacman::taxonomy_state::*;

#[cfg(test)]
mod tests {
    use super::*;
    use tux_abi::Message;
    use tux_abi::TaxonomyKind;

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
