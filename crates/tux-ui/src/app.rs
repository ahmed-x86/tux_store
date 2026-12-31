//! Window creation and wiring of every Slint callback to [`State`].

use crate::config;
use crate::state::{self, with_state, State};
use crate::{convert, links, MainWindow, Strings, Theme};
use slint::{ComponentHandle, PlatformError, Timer, TimerMode};
use std::rc::Rc;
use std::time::Duration;
use tux_abi::Bus;

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(250);
const CONSOLE_FLUSH: Duration = Duration::from_millis(100);
const COVER_ROTATE: Duration = Duration::from_secs(7);
/// How often the memory governor samples the process's RSS. Only the budget
/// check happens here; the reactions (icon LRU, cache eviction…) run on the
/// modules that receive the `MemoryTick`.
const MEM_TICK: Duration = Duration::from_secs(4);
const DETAILED_LOG_TICK: Duration = Duration::from_secs(1);

pub fn run(bus: Bus) -> Result<(), PlatformError> {
    let ui = MainWindow::new()?;

    let cfg = config::load();
    ui.global::<Theme>().set_is_dark(cfg.dark);
    ui.global::<Theme>().set_reduce_motion(cfg.reduce_motion);
    ui.global::<Strings>().set_app_subtitle(format!("for {}", detect_distro_name()).into());
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());

    let st = State::new(ui.as_weak(), bus);
    st.bind(&ui);
    state::install(st);

    wire(&ui);

    // Copy the pacman console into Slint a few times per second instead of on
    // every output chunk. Must stay alive while the event loop runs.
    let flush_timer = Timer::default();
    flush_timer.start(TimerMode::Repeated, CONSOLE_FLUSH, || {
        with_state(|st| st.flush_console());
    });

    let cover_timer = Timer::default();
    cover_timer.start(TimerMode::Repeated, COVER_ROTATE, || {
        with_state(|st| st.tick_featured_covers());
    });

    // Memory governor: every few seconds, read the process RSS and publish a
    // `MemoryTick`; the modules react only when over budget (see DOCS/MEMORY_GOVERNOR.md).
    let mem_timer = Timer::default();
    mem_timer.start(TimerMode::Repeated, MEM_TICK, || {
        with_state(|st| st.mem_tick());
    });

    // Detailed diagnostic log: when enabled in Settings, snapshots UI state,
    // every loaded image/icon, and per-part RAM every 1 second on a background thread.
    let detailed_log_timer = Timer::default();
    detailed_log_timer.start(TimerMode::Repeated, DETAILED_LOG_TICK, || {
        with_state(|st| st.tick_detailed_log());
    });

    with_state(|st| {
        st.startup();
        // Deep links: `-open-page PAGE [ARG]`, the legacy `openpackage NAME`
        // / `openpkgfile PATH`, and a bare local package file path from the
        // file manager's "Open With".
        let mut args = std::env::args().skip(1);
        match args.next().as_deref() {
            Some("-open-page" | "--open-page" | "open-page") => {
                crate::cli::apply(st, args.collect());
            }
            Some("openpackage") => {
                if let Some(name) = args.next() {
                    st.open_by_name(name);
                }
            }
            Some("openpkgfile") => {
                if let Some(path) = args.next() {
                    st.open_local_file_arg(&path);
                }
            }
            Some(arg) if is_local_pkg_arg(arg) => st.open_local_file_arg(arg),
            _ => {}
        }
    });

    let result = ui.run();
    drop(cover_timer);
    drop(flush_timer);
    drop(mem_timer);
    drop(detailed_log_timer);
    state::clear();
    result
}

fn wire(ui: &MainWindow) {
    // ── search (debounced while typing, immediate on Enter) ──
    let debounce = Rc::new(Timer::default());
    ui.on_search_edited({
        let debounce = debounce.clone();
        move |text| {
            let text = text.to_string();
            debounce.start(TimerMode::SingleShot, SEARCH_DEBOUNCE, move || {
                with_state(|st| st.start_search(&text));
            });
        }
    });
    ui.on_search_submitted({
        let debounce = debounce.clone();
        move |text| {
            debounce.stop();
            with_state(|st| st.start_search(&text));
        }
    });
    ui.on_home_clicked({
        let debounce = debounce.clone();
        move || {
            debounce.stop();
            with_state(|st| {
                st.start_search("");
                st.request_home();
            });
        }
    });
    ui.on_search_source_pkg_toggled(|on| {
        with_state(|st| st.set_search_source_pkg(on));
    });
    ui.on_search_source_flatpak_toggled(|on| {
        with_state(|st| st.set_search_source_flatpak(on));
    });
    ui.on_request_more_results(|| {
        with_state(|st| st.more_search());
    });

    // ── side menu ──
    ui.on_menu_home(|| {
        with_state(|st| st.menu_home());
    });
    ui.on_menu_browse(|section| {
        with_state(|st| st.open_browse(section));
    });
    ui.on_browse_back_clicked(|| {
        with_state(|st| st.browse_back());
    });
    ui.on_browse_entry_clicked(|entry| {
        with_state(|st| st.browse_entry_clicked(entry));
    });
    ui.on_browse_app_clicked(|pkg| {
        with_state(|st| st.app_clicked(convert::from_ui(&pkg)));
    });
    ui.on_browse_more_clicked(|| {
        with_state(|st| st.browse_more());
    });
    ui.on_browse_pkg_filter_changed(|filter| {
        with_state(|st| st.set_browse_pkg_filter(filter));
    });
    ui.on_browse_pkg_type_filter_changed(|filter| {
        with_state(|st| st.set_browse_pkg_type_filter(filter));
    });
    // Lazy images: Slint reports only the cards / rows on screen.
    ui.on_home_icons_needed(|row, first, last| {
        with_state(|st| st.home_icons_needed(row, first, last));
    });
    ui.on_search_icons_needed(|first, last| {
        with_state(|st| st.search_icons_needed(first, last));
    });
    ui.on_installed_icons_needed(|first, last| {
        with_state(|st| st.installed_icons_needed(first, last));
    });
    ui.on_updates_icons_needed(|first, last| {
        with_state(|st| st.updates_icons_needed(first, last));
    });
    ui.on_browse_icons_needed(|first, last| {
        with_state(|st| st.browse_icons_needed(first, last));
    });
    ui.on_addons_icons_needed(|first, last| {
        with_state(|st| st.addons_icons_needed(first, last));
    });
    ui.on_browse_icon_needed(|key| {
        with_state(|st| st.browse_icon_needed(key.to_string()));
    });

    // ── tabs ──
    ui.on_tab_changed(|tab| {
        with_state(|st| st.tab_changed(tab));
    });
    ui.on_installed_filter_edited(|text| {
        with_state(|st| st.set_installed_filter(&text));
    });
    ui.on_installed_type_filter_changed(|filter| {
        with_state(|st| st.set_installed_type_filter(filter));
    });
    ui.on_request_more_installed(|| {
        with_state(|st| st.more_installed());
    });
    ui.on_refresh_updates(|| {
        with_state(|st| st.request_updates());
    });
    ui.on_upgrade_all(|| {
        with_state(|st| st.upgrade_all());
    });
    ui.on_downgrade_continue(|| {
        with_state(|st| st.downgrade_continue());
    });
    ui.on_downgrade_all(|| {
        with_state(|st| st.downgrade_all());
    });
    ui.on_downgrade_selected(|| {
        with_state(|st| st.downgrade_selected());
    });
    ui.on_downgrade_cancel(|| {
        with_state(|st| st.downgrade_cancel());
    });
    ui.on_downgrade_toggle(|i| {
        with_state(|st| st.downgrade_toggle(usize::try_from(i).unwrap_or(usize::MAX)));
    });

    // ── details ──
    // Don't let the window be closed while a script is changing the system.
    {
        let weak = ui.as_weak();
        ui.window().on_close_requested(move || {
            let busy = weak
                .upgrade()
                .is_some_and(|u| u.get_script_active() && u.get_script_view().busy);
            if busy {
                slint::CloseRequestResponse::KeepWindowShown
            } else {
                slint::CloseRequestResponse::HideWindow
            }
        });
    }
    ui.on_app_clicked(|pkg| {
        with_state(|st| st.app_clicked(convert::from_ui(&pkg)));
    });
    ui.on_preview_package(|pkg| {
        with_state(|st| st.preview_package(convert::from_ui(&pkg)));
    });
    ui.on_run_script_clicked(|| {
        with_state(|st| st.run_current_script());
    });
    ui.on_uninstall_script_clicked(|| {
        with_state(|st| st.uninstall_current_script());
    });
    ui.on_eval_script_clicked(|| {
        with_state(|st| st.eval_current_script());
    });
    ui.on_script_button_clicked(|i| {
        with_state(|st| st.script_button(usize::try_from(i).unwrap_or(usize::MAX)));
    });
    ui.on_script_option_toggled(|i| {
        with_state(|st| st.script_option_toggled(usize::try_from(i).unwrap_or(usize::MAX)));
    });
    ui.on_script_input_edited(|text| {
        with_state(|st| st.script_input_edited(&text));
    });
    ui.on_script_pick_clicked(|| {
        with_state(|st| st.script_pick_path());
    });
    ui.on_back_clicked(|| {
        with_state(|st| st.back());
    });
    ui.on_forward_clicked(|| {
        with_state(|st| st.forward());
    });
    ui.on_install_clicked(|| {
        with_state(|st| st.install_current());
    });
    ui.on_install_file_clicked(|| {
        with_state(|st| st.install_file_current());
    });
    ui.on_update_clicked(|| {
        with_state(|st| st.update_current());
    });
    ui.on_remove_clicked(|flag| {
        with_state(|st| st.remove_current(&flag));
    });
    ui.on_addon_clicked(|name| {
        with_state(|st| st.open_by_name(name.to_string()));
    });
    ui.on_view_all_addons_clicked(|| {
        with_state(|st| st.show_addons());
    });
    ui.on_open_url(|repo, name| {
        links::open(&links::package_url(&repo, &name));
    });
    ui.on_open_link(|url| {
        // scripts are validated on load, but never hand anything but a web link to xdg-open
        if tux_abi::script::is_valid_web_url(&url) {
            links::open(&url);
        } else {
            log::warn!("refused to open a non-web link from a script");
        }
    });

    // ── home banner ──
    ui.on_cover_prev(|| {
        with_state(|st| st.step_cover(false));
    });
    ui.on_cover_next(|| {
        with_state(|st| st.step_cover(true));
    });
    ui.on_cover_clicked(|| {
        with_state(|st| st.open_cover());
    });

    // ── settings ──
    ui.on_theme_changed(|dark| {
        let mut cfg = config::load();
        cfg.dark = dark;
        config::save(&cfg);
    });
    ui.on_reduce_motion_changed(|rm| {
        let mut cfg = config::load();
        cfg.reduce_motion = rm;
        config::save(&cfg);
    });
    ui.on_engine_selected(|key| {
        with_state(|st| st.set_engine(&key));
    });
    ui.on_second_nav_clicked(|id| {
        with_state(|st| st.second_nav_clicked(id.as_str()));
    });
    ui.on_second_manager_opened(|id| {
        with_state(|st| {
            if id.as_str() == "flatpak" {
                st.open_flatpak_settings();
            }
        });
    });
    ui.on_clear_icon_cache(|| {
        with_state(|st| st.clear_icon_cache());
    });
    ui.on_detailed_log_toggled(|on| {
        with_state(|st| st.set_detailed_log(on));
    });
    ui.on_clear_log_confirmed(|| {
        with_state(|st| st.clear_detailed_log());
    });

    // ── Flatpak page / settings ──
    ui.on_menu_flatpak(|| {
        with_state(|st| st.open_flatpak_page());
    });
    ui.on_flatpak_back(|| {
        with_state(|st| st.flatpak_back());
    });
    ui.on_flatpak_tab_changed(|tab| {
        with_state(|st| st.flatpak_tab_changed(tab));
    });
    ui.on_flatpak_query_edited(|q| {
        with_state(|st| st.flatpak_query_edited(q.as_str()));
    });
    ui.on_flatpak_app_clicked(|pkg| {
        with_state(|st| st.flatpak_app_clicked(pkg));
    });
    ui.on_flatpak_details_back(|| {
        with_state(|st| st.flatpak_details_back());
    });
    ui.on_flatpak_install(|scope| {
        with_state(|st| st.flatpak_install(scope));
    });
    ui.on_flatpak_remove(|| {
        with_state(|st| st.flatpak_remove());
    });
    ui.on_flatpak_update(|| {
        with_state(|st| st.flatpak_update());
    });
    ui.on_flatpak_upgrade_all(|| {
        with_state(|st| st.flatpak_upgrade_all());
    });
    ui.on_flatpak_refresh(|scope| {
        with_state(|st| st.flatpak_refresh(scope));
    });
    ui.on_flatpak_repair(|| {
        with_state(|st| st.flatpak_repair());
    });
    ui.on_flatpak_cleanup(|| {
        with_state(|st| st.flatpak_cleanup());
    });
    ui.on_flatpak_run(|| {
        with_state(|st| st.flatpak_run());
    });
    ui.on_flatpak_kill(|| {
        with_state(|st| st.flatpak_kill());
    });
    ui.on_flatpak_enabled_toggled(|v| {
        with_state(|st| st.flatpak_enabled_toggled(v));
    });
    ui.on_flatpak_scope_changed(|v| {
        with_state(|st| st.flatpak_scope_changed(v));
    });
    ui.on_flatpak_remote_remove(|name, scope| {
        with_state(|st| st.flatpak_remote_remove(name.as_str(), scope.as_str()));
    });
    ui.on_flatpak_remote_add(|name, url, scope, gpg| {
        with_state(|st| st.flatpak_remote_add(name.as_str(), url.as_str(), scope.as_str(), gpg));
    });
    ui.on_flatpak_remote_modify(|name, scope, new_name, new_url, gpg| {
        with_state(|st| {
            st.flatpak_remote_modify(
                name.as_str(),
                scope.as_str(),
                new_name.as_str(),
                new_url.as_str(),
                gpg,
            )
        });
    });
    ui.on_show_console_clicked(|| {
        with_state(|st| st.open_console());
    });
}

fn is_local_pkg_arg(arg: &str) -> bool {
    let p = std::path::Path::new(arg);
    p.is_file() && tux_prime_package_manager::detect_engine().is_valid_local_package(p)
}

fn detect_distro_name() -> String {
    let Ok(content) = std::fs::read_to_string("/etc/os-release") else {
        return "Linux".to_string();
    };
    let mut name: Option<String> = None;
    let mut pretty: Option<String> = None;
    for line in content.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("NAME=") {
            let v = val.trim_matches(|c| c == '"' || c == '\'').trim();
            if !v.is_empty() {
                name = Some(v.to_string());
            }
        } else if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
            let v = val.trim_matches(|c| c == '"' || c == '\'').trim();
            if !v.is_empty() {
                pretty = Some(v.to_string());
            }
        }
    }
    name.or(pretty).unwrap_or_else(|| "Linux".to_string())
}
