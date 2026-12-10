//! Pure pacman logic, free of any bus/FFI concerns so it is easy to test.

pub mod engine;
pub mod info;
pub mod localdb;
pub mod progress;
pub mod queries;
pub mod runner;
pub mod taxonomy;
pub mod taxonomy_state;
pub mod transaction;
pub mod vercmp;

pub use engine::PacmanEngine;

/// Unique string compiled into every binary that links this backend.
/// `packaging/verify-build.sh` greps the built artifacts for it, which is how
/// an excluded backend is proven absent (the pure-Rust backends add no
/// `NEEDED` entry, and release builds are stripped).
pub const BACKEND_MARKER: &str = "tux-backend-marker:pacman";
