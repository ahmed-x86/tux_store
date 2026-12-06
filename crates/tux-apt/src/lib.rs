//! # tux-apt — the apt/dpkg backend
//!
//! Mirrors `tux-pacman` (runner, info parsers, dpkg localdb, queries,
//! taxonomy, progress, version comparison). It builds as an **rlib** routed
//! through `tux-prime-package-manager` when the detected backend is apt.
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
