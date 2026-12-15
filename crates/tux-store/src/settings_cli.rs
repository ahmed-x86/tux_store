//! Headless settings commands.
//!
//! `tux-store --settings`, `--get`, `--set`, `--clear-cache` and
//! `--reset-settings` run in the host *before* any `libtux_*.so` module is
//! loaded. They never create a window, so they also work on a machine where
//! the GUI cannot start (no display, missing modules, …).
//!
//! They read and write the same `~/.config/tux-store/config.json` as the
//! Settings page (through [`tux_abi::config`]) and clear the same
//! `~/.cache/tux-store` directory as its **Clear cache** button. Engine ids are
//! validated against the engines this build actually offers, so a saved value
//! can never make the next start fall back silently.
//!
//! The syntax is documented in `DOCS/OPEN_CLI.md`.

use std::fs;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use tux_abi::config::{self, Config};
use tux_abi::package_engine::EngineOption;
use tux_abi::paths;

/// Every first argument this module answers. Leading dashes are optional, so
/// `--set`, `-set` and `set` are the same command.
const FLAGS: &[&str] = &[
    "settings",
    "get",
    "set",
    "clear-cache",
    "clear-icon-cache",
    "reset-settings",
];

const USAGE: &str = "usage:
  tux-store --settings [--json]        print the saved settings and cache size
  tux-store --get KEY                  print one value
  tux-store --set KEY VALUE            change theme, reduce-motion or engine
  tux-store --clear-cache              delete ~/.cache/tux-store
  tux-store --reset-settings           restore the defaults

keys: theme (dark|light), reduce-motion (on|off), engine (ID|LABEL|auto)";

/// Is this command line a settings command instead of a window launch?
pub fn is_requested(args: &[String]) -> bool {
    args.first()
        .is_some_and(|arg| FLAGS.contains(&flag(arg).as_str()))
}

/// Run one settings command. The caller exits with the returned status.
pub fn run(args: &[String]) -> ExitCode {
    let name = args.first().map(|arg| flag(arg)).unwrap_or_default();
    match name.as_str() {
        "settings" => print_settings(&args[1..]),
        "get" => get(&args[1..]),
        "set" => set(&args[1..]),
        "clear-cache" | "clear-icon-cache" => clear_cache(),
        "reset-settings" => reset(),
        _ => {
            eprintln!("tux-store: unknown settings command {name:?}\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

/// `--set`, `--GET` and `--clear-cache` all reach the same command once the
/// leading dashes are stripped.
fn flag(arg: &str) -> String {
    arg.trim_start_matches('-').to_ascii_lowercase()
}

/// Keys accept `_` and spaces as `-` (`reduce_motion`, `reduce motion`).
fn key(arg: &str) -> String {
    flag(arg).replace(['_', ' '], "-")
}

/// The engines this build offers right now, exactly as the Settings page sees
/// them: the active engine's own options plus the compiled alternatives of its
/// family.
struct Engines {
    active: String,
    options: Vec<EngineOption>,
}

fn engines() -> Engines {
    let (engine, _notices) = tux_prime_package_manager::detect_engine_with_notice();
    let options =
        tux_prime_package_manager::family_engine_options(engine.kind(), engine.available_engines());
    Engines {
        active: engine.active_engine_id(),
        options,
    }
}

fn find_engine<'a>(options: &'a [EngineOption], value: &str) -> Option<&'a EngineOption> {
    let value = value.trim();
    options
        .iter()
        .find(|opt| opt.id.eq_ignore_ascii_case(value) || opt.label.eq_ignore_ascii_case(value))
}

fn print_settings(rest: &[String]) -> ExitCode {
    let cfg = config::load();
    let engines = engines();
    let cache = paths::cache_dir();
    let (files, bytes) = dir_stats(&cache);

    if rest.iter().any(|arg| flag(arg) == "json") {
        let json = serde_json::json!({
            "file": config::file().to_string_lossy(),
            "theme": if cfg.dark { "dark" } else { "light" },
            "dark": cfg.dark,
            "reduce_motion": cfg.reduce_motion,
            "detailed_log": cfg.detailed_log,
            "detailed_log_file": paths::detailed_log_file().to_string_lossy(),
            "engine": cfg.engine,
            "active_engine": engines.active,
            "engines": engines.options.iter().map(|opt| serde_json::json!({
                "id": opt.id,
                "label": opt.label,
                "family": opt.family,
            })).collect::<Vec<_>>(),
            "cache_dir": cache.to_string_lossy(),
            "cache_files": files,
            "cache_bytes": bytes,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json).unwrap_or_else(|_| "{}".into())
        );
        return ExitCode::SUCCESS;
    }

    println!("settings file:  {}", config::file().display());
    println!(
        "theme:          {}",
        if cfg.dark { "dark" } else { "light" }
    );
    println!(
        "reduce motion:  {}",
        if cfg.reduce_motion { "on" } else { "off" }
    );
    println!(
        "detailed log:   {} ({})",
        if cfg.detailed_log { "on" } else { "off" },
        paths::detailed_log_file().display()
    );
    match cfg.engine.as_deref() {
        None => println!("engine:         auto ({})", engines.active),
        Some(saved) => match find_engine(&engines.options, saved) {
            Some(opt) => println!("engine:         {} ({})", opt.id, opt.label),
            None => {
                println!("engine:         {saved} (not offered by this build)");
                println!(
                    "                the next start will use {}; run `tux-store --set engine auto` to clear it",
                    engines.active
                );
            }
        },
    }
    println!(
        "engines here:   {}",
        if engines.options.is_empty() {
            "none".to_string()
        } else {
            engines
                .options
                .iter()
                .map(|opt| format!("{} ({})", opt.id, opt.label))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    println!(
        "cache:          {} ({} files, {})",
        cache.display(),
        files,
        human_bytes(bytes)
    );
    ExitCode::SUCCESS
}

fn get(rest: &[String]) -> ExitCode {
    let Some(raw_key) = rest.first() else {
        eprintln!("tux-store: --get needs a key\n{USAGE}");
        return ExitCode::FAILURE;
    };
    let cfg = config::load();
    match key(raw_key).as_str() {
        "theme" | "theme-mode" | "appearance" => {
            println!("{}", if cfg.dark { "dark" } else { "light" });
        }
        "dark" | "dark-mode" => println!("{}", cfg.dark),
        "reduce-motion" | "motion" | "animations" => {
            println!("{}", if cfg.reduce_motion { "on" } else { "off" });
        }
        "detailed-log" | "log" | "enable-log" => {
            println!("{}", if cfg.detailed_log { "on" } else { "off" });
        }
        "detailed-log-file" | "log-file" => {
            println!("{}", paths::detailed_log_file().display());
        }
        "engine" | "backend" => match cfg.engine.as_deref() {
            Some(saved) => println!("{saved}"),
            None => println!("auto"),
        },
        "file" | "config" | "config-file" => println!("{}", config::file().display()),
        "cache" | "cache-dir" => println!("{}", paths::cache_dir().display()),
        other => {
            eprintln!("tux-store: unknown setting {other:?}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn set(rest: &[String]) -> ExitCode {
    let Some(raw_key) = rest.first() else {
        eprintln!("tux-store: --set needs a key and a value\n{USAGE}");
        return ExitCode::FAILURE;
    };
    let Some(value) = rest.get(1).map(|v| v.trim()).filter(|v| !v.is_empty()) else {
        eprintln!("tux-store: --set {} needs a value\n{USAGE}", key(raw_key));
        return ExitCode::FAILURE;
    };

    let mut cfg = config::load();
    let summary = match key(raw_key).as_str() {
        "theme" | "theme-mode" | "appearance" => match theme_is_dark(value) {
            Some(dark) => {
                cfg.dark = dark;
                format!("theme: {}", if dark { "dark" } else { "light" })
            }
            None => {
                eprintln!("tux-store: theme must be dark or light (got {value:?})");
                return ExitCode::FAILURE;
            }
        },
        "reduce-motion" | "motion" | "animations" => match parse_switch(value) {
            Some(on) => {
                cfg.reduce_motion = on;
                format!("reduce motion: {}", if on { "on" } else { "off" })
            }
            None => {
                eprintln!("tux-store: reduce-motion must be on or off (got {value:?})");
                return ExitCode::FAILURE;
            }
        },
        "detailed-log" | "log" | "enable-log" => match parse_switch(value) {
            Some(on) => {
                cfg.detailed_log = on;
                format!("detailed log: {}", if on { "on" } else { "off" })
            }
            None => {
                eprintln!("tux-store: detailed-log must be on or off (got {value:?})");
                return ExitCode::FAILURE;
            }
        },
        "engine" | "backend" => {
            if is_auto(value) {
                cfg.engine = None;
                "engine: auto".to_string()
            } else {
                let engines = engines();
                let Some(option) = find_engine(&engines.options, value) else {
                    eprintln!("tux-store: engine {value:?} is not offered by this build");
                    if engines.options.is_empty() {
                        eprintln!("  this build offers no selectable engine");
                    } else {
                        eprintln!(
                            "  available: {}",
                            engines
                                .options
                                .iter()
                                .map(|opt| format!("{} ({})", opt.id, opt.label))
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                    eprintln!("  use `tux-store --set engine auto` for automatic detection");
                    return ExitCode::FAILURE;
                };
                cfg.engine = Some(option.id.clone());
                format!("engine: {} ({})", option.id, option.label)
            }
        }
        other => {
            eprintln!("tux-store: unknown setting {other:?}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(e) = config::try_save(&cfg) {
        eprintln!("tux-store: cannot save {}: {e}", config::file().display());
        return ExitCode::FAILURE;
    }
    println!("{summary}");
    println!("saved to {}", config::file().display());
    println!("A running Tux Store window keeps its old settings until it is restarted.");
    ExitCode::SUCCESS
}

fn reset() -> ExitCode {
    let cfg = Config::default();
    if let Err(e) = config::try_save(&cfg) {
        eprintln!("tux-store: cannot save {}: {e}", config::file().display());
        return ExitCode::FAILURE;
    }
    println!("Settings reset to defaults (theme: dark, reduce motion: off, engine: auto).");
    println!("saved to {}", config::file().display());
    ExitCode::SUCCESS
}

fn theme_is_dark(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "dark" => Some(true),
        "light" => Some(false),
        other => parse_switch(other),
    }
}

fn parse_switch(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" | "enable" | "enabled" => Some(true),
        "off" | "false" | "no" | "0" | "disable" | "disabled" => Some(false),
        _ => None,
    }
}

fn is_auto(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "auto" | "automatic" | "default" | "detected" | "reset"
    )
}

fn clear_cache() -> ExitCode {
    let root = paths::cache_dir();
    if !root.exists() {
        println!("Cache is already empty ({})", root.display());
        return ExitCode::SUCCESS;
    }
    if !is_our_cache(&root) {
        eprintln!(
            "tux-store: refusing to clear unexpected cache path {}",
            root.display()
        );
        return ExitCode::FAILURE;
    }
    let (files, bytes) = dir_stats(&root);
    match clear_contents(&root) {
        Ok(()) => {
            println!(
                "Cleared {files} cached files ({}) from {}",
                human_bytes(bytes),
                root.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("tux-store: could not clear all of {}: {e}", root.display());
            ExitCode::FAILURE
        }
    }
}

/// Mirror of the thumbnail module's safety check: only the store's own,
/// absolute `…/tux-store` cache directory is ever emptied.
fn is_our_cache(root: &Path) -> bool {
    root.is_absolute()
        && root.file_name().is_some_and(|name| name == paths::APP_DIR)
        && root
            .parent()
            .is_some_and(|parent| parent.parent().is_some())
}

/// Remove every entry *inside* `root` (the directory itself stays). Symlinks
/// are removed, never followed.
fn clear_contents(root: &Path) -> io::Result<()> {
    let mut first_error = None;
    for entry in fs::read_dir(root)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                first_error.get_or_insert(e);
                continue;
            }
        };
        let path = entry.path();
        let is_dir = fs::symlink_metadata(&path)
            .map(|meta| meta.file_type().is_dir())
            .unwrap_or(false);
        let result = if is_dir {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        if let Err(e) = result {
            first_error.get_or_insert(e);
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Number of files and total byte size under `dir`, without following
/// symlinks (a broken cache entry must not point the walk somewhere else).
fn dir_stats(dir: &Path) -> (u64, u64) {
    let mut files = 0;
    let mut bytes = 0;
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_dir() {
            let (f, b) = dir_stats(&path);
            files += f;
            bytes += b;
        } else {
            files += 1;
            bytes += meta.len();
        }
    }
    (files, bytes)
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_accept_one_or_two_dashes_and_any_case() {
        assert_eq!(flag("--SET"), "set");
        assert_eq!(flag("-settings"), "settings");
        assert_eq!(flag("clear_cache"), "clear_cache");
        assert_eq!(key("reduce_motion"), "reduce-motion");
        assert_eq!(key("reduce motion"), "reduce-motion");
        assert_eq!(key("--reduce-motion"), "reduce-motion");
    }

    #[test]
    fn switches_are_forgiving_but_reject_typos() {
        assert_eq!(parse_switch("ON"), Some(true));
        assert_eq!(parse_switch("true"), Some(true));
        assert_eq!(parse_switch("0"), Some(false));
        assert_eq!(parse_switch("no"), Some(false));
        assert_eq!(parse_switch("maybe"), None);
    }

    #[test]
    fn themes_are_named_or_switches() {
        assert_eq!(theme_is_dark("dark"), Some(true));
        assert_eq!(theme_is_dark("Light"), Some(false));
        assert_eq!(theme_is_dark("on"), Some(true));
        assert_eq!(theme_is_dark("off"), Some(false));
        assert_eq!(theme_is_dark("blue"), None);
    }

    #[test]
    fn auto_engine_spellings_clear_the_saved_value() {
        for value in ["auto", "AUTOMATIC", "reset", "default", "detected"] {
            assert!(is_auto(value), "{value}");
        }
        assert!(!is_auto("direct"));
    }

    #[test]
    fn engine_ids_and_labels_both_match() {
        let options = vec![EngineOption {
            id: "direct".into(),
            label: "Direct pacman".into(),
            description: String::new(),
            family: "arch".into(),
        }];
        assert_eq!(
            find_engine(&options, "DIRECT").map(|o| o.id.as_str()),
            Some("direct")
        );
        assert_eq!(
            find_engine(&options, "direct pacman").map(|o| o.id.as_str()),
            Some("direct")
        );
        assert!(find_engine(&options, "libalpm").is_none());
    }

    #[test]
    fn our_cache_is_only_an_absolute_tux_store_directory() {
        assert!(is_our_cache(Path::new("/home/a/.cache/tux-store")));
        assert!(!is_our_cache(Path::new("/home/a/.cache")));
        assert!(!is_our_cache(Path::new("tux-store")));
        assert!(!is_our_cache(Path::new("/tux-store")));
    }

    #[test]
    fn byte_sizes_read_naturally() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1023), "1023 B");
        assert_eq!(human_bytes(1024), "1.0 KiB");
        assert_eq!(human_bytes(1536), "1.5 KiB");
    }
}
