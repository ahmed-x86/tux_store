//! # tux-dnf — the dnf/rpm backend
//!
//! Mirrors `tux-pacman` and `tux-apt` (runner, parsers, queries, taxonomy,
//! progress, version comparison) and deliberately links **no C library**:
//! no `librpm`, no `libdnf`. Everything is a subprocess (`dnf`, `rpm`) or a
//! plain file read, so the portable Ubuntu/.deb build stays dlopen-free.
//!
//! It builds as an **rlib** routed through `tux-prime-package-manager` when
//! the detected backend is dnf.

pub mod engine;
pub mod info;
pub mod progress;
pub mod queries;
pub mod runner;
pub mod taxonomy;
pub mod transaction;
pub mod vercmp;

pub use engine::DnfEngine;
pub use vercmp::{rpmvercmp, vercmp_cmp};

/// Unique string compiled into every binary that links this backend.
/// `packaging/verify-build.sh` greps the built artifacts for it, which is how
/// an excluded backend is proven absent (the pure-Rust backends add no
/// `NEEDED` entry, and release builds are stripped).
pub const BACKEND_MARKER: &str = "tux-backend-marker:dnf";
