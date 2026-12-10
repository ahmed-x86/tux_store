//! Overlay package managers (Flatpak, Snap, …).
//!
//! An overlay manager **augments** the system's primary package manager
//! instead of replacing it: a machine has exactly one primary engine
//! ([`crate::package_engine::PackageEngine`]: pacman, apt, dnf) and any number
//! of overlays at the same time. They are therefore a separate trait with a
//! separate registry (`tux-prime-package-manager::overlay_registry`) and never
//! appear in `PackageEngine::available_engines()`.
//!
//! Why not a bit on `Capabilities` or one more `PackageEngine`:
//! * no distro taxonomy (categories/groups/repositories come from remotes such
//!   as Flathub), no system upgrade/downgrade in the primary sense;
//! * package ids are not names in the distro repositories
//!   (`org.mozilla.firefox`, snap names) and can collide with them, so overlay
//!   packages carry a composite id `"<overlay id>:<native id>"`
//!   (see [`overlay_package_id`]);
//! * elevation differs (Flatpak user installs need no root, Snap does);
//! * several can be enabled at once, each independently.
//!
//! The trait is a scaffold: queries default to empty and transactions to
//! "unsupported" until an overlay implements them.

use crate::package_engine::{OperationHandle, TxEmitter};
use crate::Package;

/// What an overlay can do. Plain bools so it is trivially `Copy` and comparable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OverlayCapabilities {
    pub search: bool,
    pub installed_list: bool,
    pub install: bool,
    pub remove: bool,
    pub updates: bool,
}

impl OverlayCapabilities {
    pub const NONE: Self = Self {
        search: false,
        installed_list: false,
        install: false,
        remove: false,
        updates: false,
    };
}

/// One overlay as shown in Settings > Additional sources.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    /// The tool is installed on this machine.
    pub available: bool,
    /// The overlay implements queries/transactions (false for scaffolds).
    pub implemented: bool,
}

/// Composite package id for an overlay package, e.g. `flatpak:org.mozilla.firefox`.
pub fn overlay_package_id(overlay_id: &str, native_id: &str) -> String {
    format!("{overlay_id}:{native_id}")
}

/// Split a composite id back into `(overlay id, native id)`.
pub fn split_overlay_package_id(id: &str) -> Option<(&str, &str)> {
    let (overlay, native) = id.split_once(':')?;
    if overlay.is_empty() || native.is_empty() {
        None
    } else {
        Some((overlay, native))
    }
}

/// A package manager that adds software sources next to the primary one.
pub trait OverlayEngine: Send + Sync {
    /// Stable id (`"flatpak"`, `"snap"`), also the prefix of composite package ids.
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// Is the tool installed on this machine?
    fn is_available_on_this_system(&self) -> bool;
    fn capabilities(&self) -> OverlayCapabilities {
        OverlayCapabilities::NONE
    }

    fn search(&self, _query: &str) -> Vec<Package> {
        Vec::new()
    }
    fn installed_list(&self) -> Vec<Package> {
        Vec::new()
    }
    fn install(&self, _native_id: &str, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support installs yet.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }
    fn remove(&self, _native_id: &str, emit: TxEmitter) -> OperationHandle {
        crate::package_engine::emit_output(
            &emit,
            format!("{} does not support removals yet.\n", self.display_name()),
        );
        OperationHandle::finished(-1)
    }

    /// Summary for Settings.
    fn info(&self) -> OverlayInfo {
        OverlayInfo {
            id: self.id().into(),
            label: self.display_name().into(),
            description: self.description().into(),
            available: self.is_available_on_this_system(),
            implemented: self.capabilities() != OverlayCapabilities::NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_ids_roundtrip() {
        let id = overlay_package_id("flatpak", "org.mozilla.firefox");
        assert_eq!(id, "flatpak:org.mozilla.firefox");
        assert_eq!(
            split_overlay_package_id(&id),
            Some(("flatpak", "org.mozilla.firefox"))
        );
        assert_eq!(split_overlay_package_id("firefox"), None);
        assert_eq!(split_overlay_package_id(":x"), None);
    }
}
