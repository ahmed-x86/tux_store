//! Overlay package managers — **scaffold**.
//!
//! See `tux_abi::overlay_engine` for why overlays are a separate category from
//! the primary backends. Each overlay lives behind its own Cargo feature and
//! currently only reports whether its tool is installed; queries and
//! transactions fall back to the trait defaults ("unsupported"). Following the
//! recipe in `DOCS/ENGINE_TRAIT.md`: add a type here, a feature, and one arm in
//! `tux-prime-package-manager::overlay_registry`.
//!
//! Note: Flatpak/Flathub is also available today as a standalone add-on script
//! (it installs Flatpak itself). The overlay is about browsing and installing
//! *through* an already-installed Flatpak, so the two do not overlap.

#[cfg(feature = "flatpak")]
mod flatpak {
    use tux_abi::overlay_engine::OverlayEngine;
    use tux_abi::paths::in_path;

    /// See `tux_packagekit::BACKEND_MARKER`.
    pub const BACKEND_MARKER: &str = "tux-backend-marker:flatpak";

    #[derive(Debug, Default, Clone, Copy)]
    pub struct FlatpakOverlay;

    impl FlatpakOverlay {
        pub fn new() -> Self {
            log::trace!("{}", BACKEND_MARKER);
            Self
        }
    }

    impl OverlayEngine for FlatpakOverlay {
        fn id(&self) -> &'static str {
            "flatpak"
        }
        fn display_name(&self) -> &'static str {
            "Flatpak"
        }
        fn description(&self) -> &'static str {
            "Apps from Flathub and other Flatpak remotes (not implemented yet)."
        }
        fn is_available_on_this_system(&self) -> bool {
            in_path("flatpak")
        }
    }
}
#[cfg(feature = "flatpak")]
pub use flatpak::{FlatpakOverlay, BACKEND_MARKER as FLATPAK_MARKER};

#[cfg(feature = "snap")]
mod snap {
    use tux_abi::overlay_engine::OverlayEngine;
    use tux_abi::paths::in_path;

    pub const BACKEND_MARKER: &str = "tux-backend-marker:snap";

    #[derive(Debug, Default, Clone, Copy)]
    pub struct SnapOverlay;

    impl SnapOverlay {
        pub fn new() -> Self {
            log::trace!("{}", BACKEND_MARKER);
            Self
        }
    }

    impl OverlayEngine for SnapOverlay {
        fn id(&self) -> &'static str {
            "snap"
        }
        fn display_name(&self) -> &'static str {
            "Snap"
        }
        fn description(&self) -> &'static str {
            "Apps from the Snap Store (not implemented yet)."
        }
        fn is_available_on_this_system(&self) -> bool {
            in_path("snap")
        }
    }
}
#[cfg(feature = "snap")]
pub use snap::{SnapOverlay, BACKEND_MARKER as SNAP_MARKER};

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use tux_abi::overlay_engine::OverlayEngine;

    #[cfg(feature = "flatpak")]
    #[test]
    fn flatpak_scaffold_is_inert() {
        let o = super::FlatpakOverlay::new();
        assert_eq!(o.id(), "flatpak");
        assert!(o.search("x").is_empty());
        assert!(!o.info().implemented);
    }

    #[cfg(feature = "snap")]
    #[test]
    fn snap_scaffold_is_inert() {
        let o = super::SnapOverlay::new();
        assert_eq!(o.id(), "snap");
        assert!(o.installed_list().is_empty());
        assert!(!o.info().implemented);
    }
}
