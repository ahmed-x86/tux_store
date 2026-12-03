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
