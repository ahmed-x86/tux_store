//! Snap — secondary package manager scaffold.
//!
//! Apps come from the Snap Store. Only availability is implemented for now;
//! browsing and transactions are added in this folder.

use tux_abi::paths::in_path;
use tux_abi::second_package_manager::SecondPackageManager;

pub const BACKEND_MARKER: &str = "tux-backend-marker:snap";

#[derive(Debug, Default, Clone, Copy)]
pub struct SnapManager;

impl SnapManager {
    pub fn new() -> Self {
        log::trace!("{}", BACKEND_MARKER);
        Self
    }
}

impl SecondPackageManager for SnapManager {
    fn id(&self) -> &'static str {
        "snap"
    }
    fn display_name(&self) -> &'static str {
        "Snap"
    }
    fn description(&self) -> &'static str {
        "Snap apps (not implemented yet)."
    }
    fn is_available_on_this_system(&self) -> bool {
        in_path("snap")
    }
}
