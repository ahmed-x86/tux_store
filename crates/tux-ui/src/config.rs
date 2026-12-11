//! Persistent user settings. The file format and the read/write helpers live
//! in [`tux_abi::config`] so the headless `tux-store --set …` commands and the
//! Settings page always agree.

pub use tux_abi::config::*;
