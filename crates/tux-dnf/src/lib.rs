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
