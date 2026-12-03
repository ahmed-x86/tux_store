//! # tux-apt — the apt/dpkg adapter
//!
//! Mirrors `tux-pacman` (runner, info parsers, dpkg localdb, queries,
//! taxonomy, progress, version comparison). It builds as:
//!
//! * an **rlib** linked into `tux-search` / `tux-install`, which dispatch to
//!   it when the detected backend is apt;
//! * an optional **cdylib** (`libtux_apt.so`) exporting the `apt` bus module.
//!   The host already treats every `.so` as optional, so pacman-only installs
//!   simply omit this file.
//!
//! No apt adapter code lives in the UI or in the script engine.

pub mod engine;
pub mod info;
pub mod localdb;
pub mod progress;
pub mod queries;
pub mod runner;
pub mod taxonomy;
pub mod transaction;
pub mod vercmp;

pub use engine::AptEngine;
