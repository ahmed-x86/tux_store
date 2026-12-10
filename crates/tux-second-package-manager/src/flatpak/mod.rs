//! Flatpak — secondary package manager scaffold.
//!
//! Apps come from Flatpak remotes (Flathub, Cosmic, …). Only availability is
//! implemented for now; browsing and transactions are added in this folder.

use tux_abi::paths::in_path;
use tux_abi::second_package_manager::SecondPackageManager;

/// See `tux_packagekit::BACKEND_MARKER`.
pub const BACKEND_MARKER: &str = "tux-backend-marker:flatpak";

#[derive(Debug, Default, Clone, Copy)]
pub struct FlatpakManager;

impl FlatpakManager {
    pub fn new() -> Self {
        log::trace!("{}", BACKEND_MARKER);
        Self
    }
}

impl SecondPackageManager for FlatpakManager {
    fn id(&self) -> &'static str {
        "flatpak"
    }
    fn display_name(&self) -> &'static str {
        "Flatpak"
    }
    fn description(&self) -> &'static str {
        "Flatpak apps (not implemented yet)."
    }
    fn is_available_on_this_system(&self) -> bool {
        in_path("flatpak")
    }
}
