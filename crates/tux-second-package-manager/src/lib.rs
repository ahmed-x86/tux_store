//! Secondary package managers — **scaffold**.
//!
//! See `tux_abi::second_package_manager` for why these are a separate category
//! from the primary backends. Every manager lives in its own folder under
//! `src/` (`flatpak/`, `snap/`), behind its own Cargo feature, and currently
//! only reports whether its tool is installed; queries and transactions fall
//! back to the trait defaults ("unsupported"). Following the recipe in
//! `DOCS/ENGINE_TRAIT.md`: add a folder, a feature, and one arm in
//! `tux-prime-package-manager::second_package_manager_registry`.
//!
//! Note: Flatpak/Flathub is also available today as a standalone add-on script
//! (it installs Flatpak itself). The secondary manager is about browsing and
//! installing *through* an already-installed Flatpak, so the two do not
//! overlap.

#[cfg(feature = "flatpak")]
mod flatpak;
#[cfg(feature = "flatpak")]
pub use flatpak::{FlatpakManager, BACKEND_MARKER as FLATPAK_MARKER};

#[cfg(feature = "snap")]
mod snap;
#[cfg(feature = "snap")]
pub use snap::{SnapManager, BACKEND_MARKER as SNAP_MARKER};

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use tux_abi::second_package_manager::SecondPackageManager;

    #[cfg(feature = "flatpak")]
    #[test]
    fn flatpak_manager_exposes_implemented_capabilities() {
        let m = super::FlatpakManager::new();
        assert_eq!(m.id(), "flatpak");
        assert_eq!(m.display_name(), "Flatpak");
        assert_eq!(m.info().implemented, m.is_available_on_this_system());
    }

    #[cfg(feature = "snap")]
    #[test]
    fn snap_scaffold_is_inert() {
        let m = super::SnapManager::new();
        assert_eq!(m.id(), "snap");
        assert!(m.installed_list().is_empty());
        assert!(!m.info().implemented);
    }
}
