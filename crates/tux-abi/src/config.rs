//! Tiny persistent user settings (`~/.config/tux-store/config.json`).
//!
//! The file belongs to the user, not to a running window: the Settings page
//! writes it, the headless `tux-store --set …` commands write it, and the UI
//! reads it once at start-up. Both sides share this module so the format can
//! never drift apart.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlatpakScopeConfig {
    #[default]
    User,
    System,
}

impl FlatpakScopeConfig {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatpakConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub default_scope: FlatpakScopeConfig,
    #[serde(default = "default_true")]
    pub show_screenshots: bool,
    #[serde(default = "default_true")]
    pub include_in_search: bool,
}

fn default_true() -> bool {
    true
}

impl Default for FlatpakConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_scope: FlatpakScopeConfig::User,
            show_screenshots: true,
            include_in_search: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_dark")]
    pub dark: bool,
    #[serde(default)]
    pub engine: Option<String>,
    /// Collapse UI animations and stop the Home carousel auto-advancing.
    #[serde(default)]
    pub reduce_motion: bool,
    /// Write a detailed 1-second diagnostic log to `paths::detailed_log_file()`
    /// (`~/.local/state/tux-store/logs/tuxstore_log.txt`).
    #[serde(default)]
    pub detailed_log: bool,
    /// Secondary Flatpak preferences (always defaulted so older configs parse).
    #[serde(default)]
    pub flatpak: FlatpakConfig,
}

fn default_dark() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            dark: true,
            engine: None,
            reduce_motion: false,
            detailed_log: false,
            flatpak: FlatpakConfig::default(),
        }
    }
}

/// `~/.config/tux-store/config.json` (or `$XDG_CONFIG_HOME/tux-store/…`).
pub fn file() -> PathBuf {
    paths::config_dir().join("config.json")
}

/// The saved settings, or the defaults when the file is missing or invalid.
pub fn load() -> Config {
    fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Save the settings, reporting failure to the caller (used by the CLI).
pub fn try_save(cfg: &Config) -> io::Result<()> {
    let path = file();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(cfg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(&path, text)
}

/// Save the settings, logging (not propagating) a failure. Used by the UI,
/// where there is no command line to print an error on.
pub fn save(cfg: &Config) {
    if let Err(e) = try_save(cfg) {
        log::warn!("cannot save settings: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, FlatpakConfig, FlatpakScopeConfig};

    #[test]
    fn the_file_format_stays_backwards_compatible() {
        let old = r#"{"dark":false}"#;
        let cfg: Config = serde_json::from_str(old).expect("old file");
        assert!(!cfg.dark);
        assert_eq!(cfg.engine, None);
        assert!(!cfg.reduce_motion);
        assert!(!cfg.detailed_log);
        assert_eq!(cfg.flatpak, FlatpakConfig::default());
        assert!(cfg.flatpak.enabled);
        assert_eq!(cfg.flatpak.default_scope, FlatpakScopeConfig::User);
        assert!(cfg.flatpak.show_screenshots);
        assert!(cfg.flatpak.include_in_search);
    }

    #[test]
    fn unknown_keys_and_round_trips_are_fine() {
        let text = serde_json::to_string(&Config {
            dark: false,
            engine: Some("direct".into()),
            reduce_motion: true,
            detailed_log: true,
            flatpak: FlatpakConfig {
                enabled: false,
                default_scope: FlatpakScopeConfig::System,
                show_screenshots: false,
                include_in_search: true,
            },
        })
        .expect("serialize");
        assert!(text.contains("\"engine\":\"direct\""));
        assert!(text.contains("\"default_scope\":\"system\""));
        let cfg: Config = serde_json::from_str(&text).expect("parse");
        assert_eq!(cfg.engine.as_deref(), Some("direct"));
        assert!(cfg.reduce_motion);
        assert!(cfg.detailed_log);
        assert!(!cfg.flatpak.enabled);
        assert_eq!(cfg.flatpak.default_scope, FlatpakScopeConfig::System);
        assert!(!cfg.flatpak.show_screenshots);
        assert!(cfg.flatpak.include_in_search);
    }
}
