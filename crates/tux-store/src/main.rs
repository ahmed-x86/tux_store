//! `tux-store` — the host executable.
//!
//! It contains no application logic. It discovers `libtux_*.so` modules,
//! gives each one the message bus, then hands the main thread to the module
//! that owns the event loop (the UI). When that returns, everything is shut
//! down in reverse order.

mod hub;
mod loader;
mod settings_cli;

use hub::Hub;
use std::process::ExitCode;
use std::sync::atomic::Ordering;

fn log_level_from_env() -> u32 {
    match std::env::var("TUX_LOG").unwrap_or_default().to_ascii_lowercase().as_str() {
        "off" => 0,
        "error" => 1,
        "warn" => 2,
        "debug" => 4,
        "trace" => 5,
        _ => 3,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = args.first().cloned().unwrap_or_default();
    if arg == "--version" || arg == "-V" {
        println!("tux-store {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    // Settings commands are intentionally answered before any module is
    // loaded: no window, no bus, no package-manager probe needs to succeed.
    if settings_cli::is_requested(&args) {
        return settings_cli::run(&args);
    }
    if arg == "--check-script" || arg.starts_with("--check-script=") {
        let file = match arg.strip_prefix("--check-script=") {
            Some(f) => f.to_string(),
            None => args.get(1).cloned().unwrap_or_default(),
        };
        if file.is_empty() {
            eprintln!("usage: tux-store --check-script FILE.json");
            return ExitCode::FAILURE;
        }
        let report = tux_abi::script_check::check_file(std::path::Path::new(&file));
        println!("{file}");
        for line in &report.lines {
            println!("{line}");
        }
        return if report.ok { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    if arg == "--dump-taxonomy" {
        // Prove that the side menu is built from this machine, not from a list:
        // prints every repo, group and category with its real package counts.
        let started = std::time::Instant::now();
        let engine = tux_prime_package_manager::detect_engine();
        let message = engine.taxonomy();
        let category_source = message.category_source.clone();
        let json = serde_json::to_string_pretty(&message).unwrap_or_default();
        println!("{json}");
        eprintln!(
            "[dump-taxonomy] {} repositories, {} group rows, {} categories from {} in {:.2?}",
            message.repositories.len(),
            message.groups.len(),
            message.categories.len(),
            category_source,
            started.elapsed()
        );
        return ExitCode::SUCCESS;
    }
    if arg == "--help" || arg == "-h" {
        println!(
            "tux-store {}\n\nUSAGE:\n  tux-store                              start the store\n  tux-store -open-page PAGE [ARG]        open a page directly (see DOCS/OPEN_CLI.md)\n  tux-store openpackage NAME             open a package page directly\n  tux-store openpkgfile FILE             open a local package file (.pkg.tar.*, .rpm, .deb)\n  tux-store --settings [--json]          print settings and cache size without opening a window\n  tux-store --get KEY                    print one setting\n  tux-store --set KEY VALUE              change a setting\n  tux-store --clear-cache                delete the thumbnail cache\n  tux-store --reset-settings             restore the default settings\n  tux-store --dump-taxonomy              print every repository, group and category as JSON\n  tux-store --check-script FILE.json     validate an add-on script and explain problems\n\nOPEN-PAGE PAGES:\n  search QUERY        package NAME        addon ID|TITLE     package-addons NAME\n  categories          category ID|TITLE   groups             group ID|TITLE\n  repos               repo ID|NAME        updates            installed\n  settings [SECTION]  second-settings [MANAGER]\n\nSETTINGS KEYS:\n  theme dark|light    reduce-motion on|off    engine ID|LABEL|auto\n  files: ~/.config/tux-store/config.json and ~/.cache/tux-store\n\nENVIRONMENT:\n  TUX_LOG=error|warn|info|debug|trace   log level (default info)\n  TUX_MODULE_DIR=DIR                    where to look for libtux_*.so\n  TUX_DATA_DIR=DIR                      data root (holds pacman/ or a legacy categories.json)",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    if arg == tux_prime_package_manager::HELPER_FLAG {
        let json = args.get(1).cloned().unwrap_or_default();
        if json.is_empty() {
            eprintln!("usage: tux-store {} JSON", tux_prime_package_manager::HELPER_FLAG);
            return ExitCode::FAILURE;
        }
        return if tux_prime_package_manager::run_privileged_helper(&json) == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let log_level = log_level_from_env();
    let hub = Hub::leak(log_level);
    let api = hub.api();

    // Detect the package manager once, before touching any module. Optional
    // backend modules are only loaded when they match it; this keeps stale
    // libtux_apt.so / libtux_dnf.so files out of a pacman process (and vice
    // versa) instead of merely skipping them after dlopen.
    let active_backend = tux_prime_package_manager::detect().kind;
    tux_abi::log::info!(
        "[host] compiled backends: {}; alternative engines: {}; secondary managers: {}",
        tux_prime_package_manager::compiled_backends().join(","),
        tux_prime_package_manager::engine_registry()
            .iter()
            .map(|e| format!("{}({})", e.id, e.family))
            .collect::<Vec<_>>()
            .join(","),
        tux_prime_package_manager::second_package_manager_infos()
            .iter()
            .map(|o| format!("{}[available={}]", o.id, o.available))
            .collect::<Vec<_>>()
            .join(","),
    );

    let Some(dir) = loader::module_dir(active_backend) else {
        eprintln!("tux-store: no libtux_*.so modules found next to the executable.\nBuild everything with `cargo build --release` (or set TUX_MODULE_DIR).");
        return ExitCode::FAILURE;
    };

    for path in loader::list_modules(&dir) {
        match loader::select(&path, active_backend) {
            loader::Selection::Load => {}
            loader::Selection::OtherBackend(kind) => {
                if log_level >= 4 {
                    eprintln!(
                        "[host] skipped {}: it belongs to {}, active backend is {}",
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                        kind.display_name(),
                        active_backend.display_name()
                    );
                }
                continue;
            }
            loader::Selection::NotAModule => {
                if log_level >= 4 {
                    eprintln!(
                        "[host] skipped {}: linked helper library, not a module",
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("?")
                    );
                }
                continue;
            }
        }
        // SAFETY: we only load files named libtux_*.so from the module dir.
        match unsafe { loader::load(&path, &api) } {
            Ok(m) => {
                eprintln!("[host] loaded module '{}' ({})", m.name, path.display());
                hub.add(loader::into_arc(m));
            }
            Err(e) => eprintln!("[host] skipped {}: {e}", path.display()),
        }
    }

    let modules = hub.snapshot();
    let Some(ui) = modules.iter().find(|m| m.main_loop) else {
        eprintln!("tux-store: no UI module (libtux_ui.so) with a main loop was loaded.");
        hub.shutdown();
        return ExitCode::FAILURE;
    };

    // Blocks until the window is closed.
    // SAFETY: `inst` is the live instance created by this very module.
    unsafe { (ui.run)(ui.inst) };

    ui.alive.store(false, Ordering::Release);
    hub.shutdown();
    ExitCode::SUCCESS
}
