//! Snapshot collection and Settings wiring for the Detailed Log System.
//!
//! Included as a child module of `state` (`#[path = "state_log.rs"] mod state_log;`)
//! so it can inspect every field of [`State`] directly without exposing internal
//! fields across the crate.

use crate::detailed_log::{
    format_bytes, now_ms, AppPartSnapshot, EventsSnapshot, IconEntrySnapshot, ImageEntrySnapshot,
    ImageStatus, LogSnapshot, UiStateSnapshot,
};
use crate::{AppView, MainWindow};
use slint::{ComponentHandle, Model};
use std::collections::HashMap;
use std::path::Path;

use super::{State, ICON_CACHE_MAX};

#[derive(Clone)]
pub(crate) struct ImageMeta {
    pub source: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub decoded_bytes: u64,
    pub load_time_ms: Option<u64>,
    pub in_disk_cache: bool,
}

#[derive(Clone)]
pub(crate) struct FailedImageMeta {
    pub name: String,
    pub source: String,
    pub reason: String,
    pub used_by: String,
}

struct StaticSvgSpec {
    name: &'static str,
    source: &'static str,
    size: &'static str,
    position: &'static str,
    owner: &'static str,
    file_bytes: u64,
    shared: bool,
    shared_with: &'static str,
    visible_when: fn(&UiContext) -> bool,
}

struct UiContext {
    view: AppView,
    menu_open: bool,
    script_active: bool,
    script_minimized: bool,
    browse_entry_open: bool,
    browse_section: i32,
    is_meta: bool,
    search_empty_banner: bool,
}

const STATIC_SVG_ICONS: &[StaticSvgSpec] = &[
    StaticSvgSpec {
        name: "penguin_bag_clean",
        source: "crates/tux-ui/ui/penguin_bag_clean.svg",
        size: "28x28",
        position: "top bar, left side (brand logo)",
        owner: "MainWindow > TopBar > BrandLogo",
        file_bytes: 2800,
        shared: true,
        shared_with: "components.slint",
        visible_when: |_| true,
    },
    StaticSvgSpec {
        name: "settings_gear",
        source: "crates/tux-ui/ui/settings.svg",
        size: "20x20",
        position: "top bar, right side",
        owner: "MainWindow > TopBar > SettingsButton",
        file_bytes: 1600,
        shared: true,
        shared_with: "SideMenu > Settings row",
        visible_when: |_| true,
    },
    StaticSvgSpec {
        name: "home_icon",
        source: "crates/tux-ui/ui/home.svg",
        size: "20x20",
        position: "tab bar / side menu",
        owner: "MainWindow > TabBar / SideMenu > Home",
        file_bytes: 1100,
        shared: true,
        shared_with: "TabBar & SideMenu",
        visible_when: |ctx| ctx.view == AppView::Main || ctx.menu_open,
    },
    StaticSvgSpec {
        name: "categories_icon",
        source: "crates/tux-ui/ui/categories.svg",
        size: "20x20",
        position: "side menu / browse header",
        owner: "SideMenu / BrowseView > Categories",
        file_bytes: 1200,
        shared: true,
        shared_with: "SideMenu & BrowseView",
        visible_when: |ctx| {
            ctx.menu_open || (ctx.view == AppView::Browse && ctx.browse_section == 0)
        },
    },
    StaticSvgSpec {
        name: "groups_icon",
        source: "crates/tux-ui/ui/groups.svg",
        size: "20x20",
        position: "side menu / browse header",
        owner: "SideMenu / BrowseView > Groups",
        file_bytes: 1200,
        shared: true,
        shared_with: "SideMenu & BrowseView",
        visible_when: |ctx| {
            ctx.menu_open || (ctx.view == AppView::Browse && ctx.browse_section == 1)
        },
    },
    StaticSvgSpec {
        name: "repositories_icon",
        source: "crates/tux-ui/ui/repositories.svg",
        size: "20x20",
        position: "side menu / browse header",
        owner: "SideMenu / BrowseView > Repositories",
        file_bytes: 1200,
        shared: true,
        shared_with: "SideMenu & BrowseView",
        visible_when: |ctx| {
            ctx.menu_open || (ctx.view == AppView::Browse && ctx.browse_section == 2)
        },
    },
    StaticSvgSpec {
        name: "info_icon",
        source: "crates/tux-ui/ui/info.svg",
        size: "18x18",
        position: "search banner / details meta card",
        owner: "SearchView / DetailsView > InfoBanner",
        file_bytes: 950,
        shared: true,
        shared_with: "SearchView & DetailsView",
        visible_when: |ctx| {
            (ctx.view == AppView::Details && ctx.is_meta) || ctx.search_empty_banner
        },
    },
    StaticSvgSpec {
        name: "check_icon",
        source: "crates/tux-ui/ui/check.svg",
        size: "16x16",
        position: "script dialog option card",
        owner: "ScriptDialog > ScriptOptionCard > Checkbox",
        file_bytes: 700,
        shared: true,
        shared_with: "components.slint & script_option_card.slint",
        visible_when: |ctx| ctx.script_active && !ctx.script_minimized,
    },
    StaticSvgSpec {
        name: "folder_icon",
        source: "crates/tux-ui/ui/folder.svg",
        size: "18x18",
        position: "script dialog path picker",
        owner: "ScriptDialog > PathPickerButton",
        file_bytes: 900,
        shared: true,
        shared_with: "components.slint & script_dialog.slint",
        visible_when: |ctx| ctx.script_active && !ctx.script_minimized,
    },
    StaticSvgSpec {
        name: "cat_audio_video",
        source: "crates/tux-ui/ui/cat-audio-video.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Audio & Video)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_developer_tools",
        source: "crates/tux-ui/ui/cat-developer-tools.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Developer Tools)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_education",
        source: "crates/tux-ui/ui/cat-education.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Education)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_games",
        source: "crates/tux-ui/ui/cat-games.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Games)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_graphics",
        source: "crates/tux-ui/ui/cat-graphics.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Graphics)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_office",
        source: "crates/tux-ui/ui/cat-office.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Office)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_science",
        source: "crates/tux-ui/ui/cat-science.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Science)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_communication",
        source: "crates/tux-ui/ui/cat-communication.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Communication)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_utilities",
        source: "crates/tux-ui/ui/cat-utilities.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Utilities)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
    StaticSvgSpec {
        name: "cat_other",
        source: "crates/tux-ui/ui/cat-other.svg",
        size: "32x32",
        position: "browse categories list",
        owner: "BrowseView > CategoryIcon (Other)",
        file_bytes: 1400,
        shared: false,
        shared_with: "",
        visible_when: |ctx| {
            ctx.view == AppView::Browse && ctx.browse_section == 0 && !ctx.browse_entry_open
        },
    },
];

impl State {
    pub(crate) fn apply_detailed_log_ui(&self, ui: &MainWindow) {
        ui.set_detailed_log_enabled(self.detailed_logger.is_enabled());
        ui.set_detailed_log_path(self.detailed_logger.log_path().to_string_lossy().as_ref().into());
        ui.set_detailed_log_filename(self.detailed_logger.file_name().into());
        ui.set_detailed_log_size(format_bytes(self.detailed_logger.current_file_size()).into());
    }

    pub fn set_detailed_log(&mut self, on: bool) {
        let mut cfg = crate::config::load();
        cfg.detailed_log = on;
        crate::config::save(&cfg);
        self.detailed_logger.set_enabled(on);
        self.recent_user_actions.push(format!(
            "toggled Enable Log -> {}",
            if on { "ON" } else { "OFF" }
        ));
        if let Some(ui) = self.ui.upgrade() {
            self.apply_detailed_log_ui(&ui);
        }
    }

    pub fn clear_detailed_log(&mut self) {
        self.detailed_logger.clear_file();
        self.recent_user_actions
            .push("cleared diagnostic log file".to_string());
        if let Some(ui) = self.ui.upgrade() {
            self.apply_detailed_log_ui(&ui);
        }
    }

    pub(crate) fn on_icon_failed(&mut self, name: String) {
        self.icon_request_times.remove(&name);
        self.record_failed_image(
            name.clone(),
            format!("package-icon://{name}"),
            "IconFailed (not found in local cache, icon theme, or remote)".to_string(),
            "IconLoader".to_string(),
        );
    }

    pub(crate) fn record_failed_image(
        &mut self,
        name: String,
        source: String,
        reason: String,
        used_by: String,
    ) {
        self.recent_errors
            .push(format!("Image failed '{name}': {reason}"));
        if self.failed_images.len() >= 100 {
            self.failed_images.remove(0);
        }
        self.failed_images.push(FailedImageMeta {
            name,
            source,
            reason,
            used_by,
        });
    }

    /// Called every 1 second by `app::run`'s timer.
    pub fn tick_detailed_log(&mut self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };

        // Keep the Settings UI file size live whenever Settings is open.
        if ui.get_view() == AppView::Settings {
            ui.set_detailed_log_size(
                format_bytes(self.detailed_logger.current_file_size()).into(),
            );
        }

        if !self.detailed_logger.is_enabled() {
            return;
        }

        let snapshot = self.build_log_snapshot(&ui);
        self.detailed_logger.submit(snapshot);
    }

    fn current_page_label(&self, ui: &MainWindow) -> String {
        match ui.get_view() {
            AppView::Main => {
                if !self.search_query.is_empty() {
                    format!("SearchView (query: \"{}\")", self.search_query)
                } else {
                    match ui.get_active_tab() {
                        1 => "UpdateTab".to_string(),
                        2 => "InstalledTab".to_string(),
                        _ => "HomeTab".to_string(),
                    }
                }
            }
            AppView::Details => {
                if let Some(pkg) = &self.current {
                    format!("DetailsView ({})", pkg.name)
                } else {
                    "DetailsView".to_string()
                }
            }
            AppView::Settings => {
                let sec = ui.get_settings_section();
                if sec.is_empty() {
                    "SettingsView".to_string()
                } else {
                    format!("SettingsView ({sec})")
                }
            }
            AppView::Addons => {
                if let Some(pkg) = &self.current {
                    format!("AddonsStore ({})", pkg.name)
                } else {
                    "AddonsStore".to_string()
                }
            }
            AppView::Browse => {
                let sec = self.browse_section.title();
                if ui.get_browse_entry_open() {
                    format!("BrowseView ({sec} > {})", ui.get_browse_entry_title())
                } else {
                    format!("BrowseView ({sec})")
                }
            }
            AppView::Flatpak => "FlatpakView".to_string(),
            AppView::SecondSettings => "SecondManagersView".to_string(),
            AppView::SecondPage => {
                format!("SecondManagerPage ({})", ui.get_second_manager_title())
            }
        }
    }

    fn build_log_snapshot(&mut self, ui: &MainWindow) -> LogSnapshot {
        let current_page = self.current_page_label(ui);
        if current_page != self.last_observed_page {
            self.recent_user_actions
                .push(format!("navigated to {current_page}"));
            self.page_stack.push(current_page.clone());
            if self.page_stack.len() > 25 {
                self.page_stack.remove(0);
            }
            self.last_observed_page = current_page.clone();
        }
        let previous_page = if self.page_stack.len() >= 2 {
            self.page_stack[self.page_stack.len() - 2].clone()
        } else {
            "none".to_string()
        };

        let view = ui.get_view();
        let active_tab = ui.get_active_tab();
        let menu_open = ui.get_menu_open();
        let script_active = ui.get_script_active();
        let script_minimized = ui.get_script_minimized();
        let browse_entry_open = ui.get_browse_entry_open();
        let browse_section = ui.get_browse_section();

        let mut open_dialogs = Vec::new();
        if menu_open {
            open_dialogs.push("SideMenu".to_string());
        }
        if ui.get_show_console() {
            open_dialogs.push("ConsoleOverlay".to_string());
        }
        if script_active {
            open_dialogs.push(if script_minimized {
                "ScriptDialog (minimized)".to_string()
            } else {
                "ScriptDialog".to_string()
            });
        }
        if ui.get_downgrade_open() {
            open_dialogs.push("DowngradeDialog".to_string());
        }
        if ui.get_clear_log_confirm_open() {
            open_dialogs.push("ClearLogConfirmDialog".to_string());
        }

        let mut visible_sections = vec!["TopBar".to_string()];
        match view {
            AppView::Main => {
                if !self.search_query.is_empty() {
                    visible_sections.push("SearchBox".to_string());
                    visible_sections.push("SearchResultsGrid".to_string());
                } else {
                    visible_sections.push("NavigationTabs".to_string());
                    match active_tab {
                        1 => visible_sections.push("UpdatesList".to_string()),
                        2 => {
                            visible_sections.push("InstalledFilterBar".to_string());
                            visible_sections.push("InstalledGrid".to_string());
                        }
                        _ => {
                            visible_sections.push("CoverCarousel".to_string());
                            visible_sections.push(format!(
                                "HomeSections ({})",
                                self.sections.row_count()
                            ));
                        }
                    }
                }
            }
            AppView::Details => {
                visible_sections.push("DetailsHeader".to_string());
                visible_sections.push("ActionButtons".to_string());
                if self.screenshots.row_count() > 0 {
                    visible_sections.push("ScreenshotGallery".to_string());
                }
                visible_sections.push("PackageSizeBreakdown".to_string());
                if !self.last_details.dependencies.is_empty() {
                    visible_sections.push("DependenciesList".to_string());
                }
                if self.suggestions.row_count() > 0 {
                    visible_sections.push("SuggestionsRow".to_string());
                }
            }
            AppView::Settings => {
                visible_sections.push("AppearanceSection".to_string());
                visible_sections.push("PackageEngineSection".to_string());
                visible_sections.push("StorageSection".to_string());
                visible_sections.push("DiagnosticLogSection".to_string());
                visible_sections.push("AboutSection".to_string());
            }
            AppView::Addons => visible_sections.push("AddonsGrid".to_string()),
            AppView::Browse => {
                if browse_entry_open {
                    visible_sections.push("BrowseFilterBar".to_string());
                    visible_sections.push("BrowsePackagesGrid".to_string());
                } else {
                    visible_sections.push("TaxonomyEntriesList".to_string());
                }
            }
            AppView::Flatpak => visible_sections.push("FlatpakView".to_string()),
            AppView::SecondSettings => visible_sections.push("SecondManagersList".to_string()),
            AppView::SecondPage => visible_sections.push("SecondManagerNavCards".to_string()),
        }

        let (scroll_position, visible_items_summary) = self.compute_scroll_summary(view, active_tab, browse_entry_open);
        let foreground = ui.window().is_visible() && !ui.window().is_minimized();
        let user_actions = std::mem::take(&mut self.recent_user_actions);

        // ── Images & Icons ───────────────────────────────────────────────
        let visible_icon_set = self.visible_icon_names();
        let ref_counts = self.compute_icon_ref_counts();
        let usage_locations = self.compute_icon_usage_locations();

        let mut images = Vec::new();
        let mut icons = Vec::new();

        // 1. Static bundled SVG icons in Slint UI
        let ui_ctx = UiContext {
            view,
            menu_open,
            script_active,
            script_minimized,
            browse_entry_open,
            browse_section,
            is_meta: self.last_details.is_meta,
            search_empty_banner: view == AppView::Main
                && !self.search_query.is_empty()
                && self.search.row_count() == 0,
        };
        for spec in STATIC_SVG_ICONS {
            let vis = (spec.visible_when)(&ui_ctx);
            // Bundled SVG source + estimated GPU/software rasterized glyph texture (~16 KB)
            let est_ram = spec.file_bytes + 16 * 1024;
            icons.push(IconEntrySnapshot {
                name: spec.name.to_string(),
                source: spec.source.to_string(),
                icon_type: "vector (SVG)".to_string(),
                size_str: spec.size.to_string(),
                position: spec.position.to_string(),
                owner: spec.owner.to_string(),
                ram_bytes: est_ram,
                ram_estimated: true,
                status: if vis {
                    "visible".to_string()
                } else {
                    "hidden".to_string()
                },
                shared: spec.shared,
                shared_with: spec.shared_with.to_string(),
            });
        }

        // 2. Cached icons in IconLru (both images & individual icons)
        for name in &self.icons.order {
            let Some(img) = self.icons.get(name) else {
                continue;
            };
            let is_vis = visible_icon_set.contains(name);
            let meta = self.icon_meta.get(name);
            let sz = img.size();
            let width = meta.map(|m| m.width).unwrap_or(sz.width);
            let height = meta.map(|m| m.height).unwrap_or(sz.height);
            let decoded_bytes = meta
                .map(|m| m.decoded_bytes)
                .unwrap_or_else(|| u64::from(width) * u64::from(height) * 4);
            let source = meta
                .map(|m| m.source.clone())
                .unwrap_or_else(|| format!("icon-cache://{name}"));
            let format = meta
                .map(|m| m.format.clone())
                .unwrap_or_else(|| "PNG".to_string());
            let load_time_ms = meta.and_then(|m| m.load_time_ms);
            let cache_location = if meta.is_some_and(|m| m.in_disk_cache) {
                "memory + disk".to_string()
            } else {
                "memory".to_string()
            };
            let refs = ref_counts.get(name).copied().unwrap_or(1);
            let used_by = usage_locations
                .get(name)
                .cloned()
                .unwrap_or_else(|| "IconLru (cached in memory)".to_string());

            images.push(ImageEntrySnapshot {
                name: format!("{name}_icon"),
                source: source.clone(),
                format: format.clone(),
                width,
                height,
                decoded_bytes,
                used_by: used_by.clone(),
                status: if is_vis {
                    ImageStatus::Visible
                } else {
                    ImageStatus::OffScreen
                },
                cache_location,
                load_time_ms,
                ref_count: refs,
                progress_label: None,
                error_reason: None,
            });

            icons.push(IconEntrySnapshot {
                name: name.clone(),
                source,
                icon_type: if format == "SVG" {
                    "vector (SVG)".to_string()
                } else {
                    format!("bitmap ({format})")
                },
                size_str: format!("{width}x{height}"),
                position: if is_vis {
                    "on screen list/card".to_string()
                } else {
                    "off-screen / cached".to_string()
                },
                owner: used_by,
                ram_bytes: decoded_bytes,
                ram_estimated: false,
                status: if is_vis {
                    "visible".to_string()
                } else {
                    "hidden".to_string()
                },
                shared: refs > 1,
                shared_with: if refs > 1 {
                    format!("{refs} components")
                } else {
                    String::new()
                },
            });
        }

        // 3. Cover images in cover_image_cache
        let active_cover_path = self
            .covers
            .get(self.cover_idx)
            .and_then(|c| c.images.first())
            .cloned();
        for (path, img) in &self.cover_image_cache {
            let sz = img.size();
            let decoded_bytes = u64::from(sz.width) * u64::from(sz.height) * 4;
            let is_vis = view == AppView::Main
                && active_tab == 0
                && self.search_query.is_empty()
                && active_cover_path.as_deref() == Some(path.as_str());
            let file_name = Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path)
                .to_string();
            let fmt = Path::new(path)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_uppercase())
                .unwrap_or_else(|| "IMG".to_string());
            images.push(ImageEntrySnapshot {
                name: file_name,
                source: path.clone(),
                format: fmt,
                width: sz.width,
                height: sz.height,
                decoded_bytes,
                used_by: "HomeTab > CoverCarousel".to_string(),
                status: if is_vis {
                    ImageStatus::Visible
                } else {
                    ImageStatus::OffScreen
                },
                cache_location: "memory + disk".to_string(),
                load_time_ms: None,
                ref_count: 1,
                progress_label: None,
                error_reason: None,
            });
        }

        // 4. Screenshots on DetailsView
        for idx in 0..self.screenshots.row_count() {
            if let Some(img) = self.screenshots.row_data(idx) {
                let sz = img.size();
                let decoded_bytes = u64::from(sz.width) * u64::from(sz.height) * 4;
                let path = self
                    .screenshot_paths
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| format!("screenshot-{idx}"));
                let file_name = Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&path)
                    .to_string();
                let fmt = Path::new(&path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_uppercase())
                    .unwrap_or_else(|| "PNG".to_string());
                images.push(ImageEntrySnapshot {
                    name: file_name,
                    source: path,
                    format: fmt,
                    width: sz.width,
                    height: sz.height,
                    decoded_bytes,
                    used_by: format!("DetailsView > ScreenshotGallery > slide #{}", idx + 1),
                    status: if view == AppView::Details {
                        ImageStatus::Visible
                    } else {
                        ImageStatus::OffScreen
                    },
                    cache_location: "memory + disk".to_string(),
                    load_time_ms: None,
                    ref_count: 1,
                    progress_label: None,
                    error_reason: None,
                });
            }
        }

        // 5. Loading images (Group C)
        for (name, started) in &self.icon_request_times {
            let elapsed = started.elapsed().as_millis();
            images.push(ImageEntrySnapshot {
                name: format!("{name}_icon"),
                source: format!("package-icon://{name}"),
                format: "pending".to_string(),
                width: 0,
                height: 0,
                decoded_bytes: 0,
                used_by: "IconLoader (in-flight)".to_string(),
                status: ImageStatus::Loading,
                cache_location: "not cached".to_string(),
                load_time_ms: Some(elapsed as u64),
                ref_count: 1,
                progress_label: Some(format!("in flight ({elapsed} ms)")),
                error_reason: None,
            });
        }

        // 6. Failed images (Group D)
        for fail in &self.failed_images {
            images.push(ImageEntrySnapshot {
                name: fail.name.clone(),
                source: fail.source.clone(),
                format: "failed".to_string(),
                width: 0,
                height: 0,
                decoded_bytes: 0,
                used_by: fail.used_by.clone(),
                status: ImageStatus::Failed,
                cache_location: "not cached".to_string(),
                load_time_ms: None,
                ref_count: 0,
                progress_label: None,
                error_reason: Some(fail.reason.clone()),
            });
        }

        // ── App Parts RAM Breakdown ──────────────────────────────────────
        let app_parts = self.build_app_parts(view, active_tab, &images);

        let events = EventsSnapshot {
            gc_events: 0,
            memory_governor_evictions: std::mem::take(&mut self.recent_mem_evictions),
            low_memory_warnings: std::mem::take(&mut self.recent_low_mem_warnings),
            errors: std::mem::take(&mut self.recent_errors),
        };

        LogSnapshot {
            timestamp_ms: now_ms(),
            uptime_secs: self.started_at.elapsed().as_secs(),
            foreground,
            ui_state: UiStateSnapshot {
                current_page,
                previous_page,
                navigation_stack: self.page_stack.clone(),
                open_dialogs,
                visible_sections,
                scroll_position,
                visible_items_summary,
                user_actions,
            },
            images,
            image_cache_count: self.icons.len(),
            image_cache_max: ICON_CACHE_MAX,
            icons,
            app_parts,
            events,
        }
    }

    fn compute_scroll_summary(
        &self,
        view: AppView,
        active_tab: i32,
        browse_entry_open: bool,
    ) -> (String, String) {
        let (key, total) = match view {
            AppView::Main if !self.search_query.is_empty() => ("search", self.search.row_count()),
            AppView::Main if active_tab == 1 => ("updates", self.updates.row_count()),
            AppView::Main if active_tab == 2 => ("installed", self.installed.row_count()),
            AppView::Main => {
                let total: usize = (0..self.sections.row_count())
                    .filter_map(|i| self.sections.row_data(i))
                    .map(|s| s.packages.row_count())
                    .sum();
                let vis: usize = self
                    .home_shelf_ranges
                    .values()
                    .map(|(f, l)| if l >= f { (l - f + 1) as usize } else { 0 })
                    .sum();
                let pct = if total > 0 {
                    ((vis as f64 / total as f64) * 100.0).min(100.0)
                } else {
                    0.0
                };
                return (
                    format!("{pct:.0}% (estimated)"),
                    format!("Visible items: {vis} of {total}"),
                );
            }
            AppView::Browse if browse_entry_open => ("browse", self.browse_packages.row_count()),
            AppView::Browse => {
                let total = self.browse_entries.row_count();
                return (
                    "n/a".to_string(),
                    format!("Visible items: {total} of {total}"),
                );
            }
            AppView::Addons => ("addons", self.addons.row_count()),
            _ => return ("n/a (not a list)".to_string(), "Visible items: n/a".to_string()),
        };

        if let Some((first, last)) = self.visible_ranges.get(key) {
            let vis = if last >= first {
                ((last - first + 1) as usize).min(total)
            } else {
                0
            };
            let pct = if total > 0 {
                (((*last as f64 + 1.0) / total as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            (
                format!("{pct:.0}% (estimated)"),
                format!("Visible items: {vis} of {total} (indices {first}..={last})"),
            )
        } else {
            (
                "0% (top)".to_string(),
                format!("Visible items: 0 of {total}"),
            )
        }
    }

    fn compute_icon_ref_counts(&self) -> HashMap<String, usize> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for n in &self.icons.order {
            *counts.entry(n.clone()).or_insert(0) += 1;
        }
        self.each_model(|m| {
            for i in 0..m.row_count() {
                if let Some(row) = m.row_data(i) {
                    if self.icons.contains_key(row.name.as_str()) {
                        *counts.entry(row.name.to_string()).or_insert(0) += 1;
                    }
                }
            }
        });
        if let Some(cur) = &self.current {
            if self.icons.contains_key(&cur.name) {
                *counts.entry(cur.name.clone()).or_insert(0) += 1;
            }
        }
        counts
    }

    fn compute_icon_usage_locations(&self) -> HashMap<String, String> {
        let mut locs: HashMap<String, String> = HashMap::new();
        for (s_idx, m) in self.section_models.iter().enumerate() {
            for i in 0..m.row_count() {
                if let Some(r) = m.row_data(i) {
                    locs.entry(r.name.to_string())
                        .or_insert_with(|| format!("HomeTab > Section #{s_idx} > item #{i}"));
                }
            }
        }
        for (model_name, m) in [
            ("SearchView > Results", &self.search),
            ("InstalledTab > Grid", &self.installed),
            ("UpdateTab > List", &self.updates),
            ("BrowseView > Packages", &self.browse_packages),
            ("AddonsStore > Grid", &self.addons),
            ("DetailsView > Suggestions", &self.suggestions),
        ] {
            for i in 0..m.row_count() {
                if let Some(r) = m.row_data(i) {
                    locs.entry(r.name.to_string())
                        .or_insert_with(|| format!("{model_name} > item #{i}"));
                }
            }
        }
        if let Some(cur) = &self.current {
            locs.entry(cur.name.clone())
                .or_insert_with(|| "DetailsView > MainAppIcon".to_string());
        }
        locs
    }

    fn build_app_parts(
        &self,
        view: AppView,
        active_tab: i32,
        images: &[ImageEntrySnapshot],
    ) -> Vec<AppPartSnapshot> {
        let images_ram: u64 = images
            .iter()
            .filter(|i| matches!(i.status, ImageStatus::Visible | ImageStatus::OffScreen))
            .map(|i| i.decoded_bytes)
            .sum();

        let pkg_bytes = 512u64; // estimated heap size per materialized Package / UiPackage struct
        let home_ram = (self.section_models.iter().map(|m| m.row_count()).sum::<usize>() as u64
            + self.featured_packages.len() as u64)
            * pkg_bytes;
        let search_ram = (self.search.row_count() + self.search_paged.all.len()) as u64 * pkg_bytes;
        let installed_ram =
            (self.installed.row_count() + self.installed_all.len()) as u64 * pkg_bytes;
        let updates_ram = self.updates.row_count() as u64 * pkg_bytes;
        let details_ram = (self.last_details.dependencies.len() as u64 * 128)
            + (self.suggestions.row_count() as u64 * pkg_bytes)
            + (self.addons.row_count() as u64 * pkg_bytes)
            + 8192;
        let browse_ram = (self.browse_entries.row_count() as u64 * 256)
            + (self.browse_packages.row_count() + self.browse_all_packages.len()) as u64
                * pkg_bytes;
        let taxonomy_ram: u64 = self
            .taxonomy_sections
            .values()
            .map(|v| v.len() as u64 * 256)
            .sum();

        vec![
            AppPartSnapshot {
                name: "Image Loader — Memory Cache".to_string(),
                what_it_does: "Keeps decoded icons, covers, and screenshots in RAM for fast display".to_string(),
                status: if !self.icon_request_times.is_empty() { "LOADING" } else { "ACTIVE" },
                doing_now: format!(
                    "Holding {} cached icons, {} covers, {} screenshots ({} loading)",
                    self.icons.len(),
                    self.cover_image_cache.len(),
                    self.screenshots.row_count(),
                    self.icon_request_times.len()
                ),
                ram_bytes: images_ram,
                estimated: false,
                source: None,
            },
            AppPartSnapshot {
                name: "UI Renderer — Slint MainWindow".to_string(),
                what_it_does: "Renders the active Slint view hierarchy, layouts, and animations".to_string(),
                status: "ACTIVE",
                doing_now: format!("Rendering {}", self.last_observed_page),
                ram_bytes: 8 * 1024 * 1024,
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "HomeTab (kept in memory)".to_string(),
                what_it_does: "Home page featured cover carousel and app shelves".to_string(),
                status: if view == AppView::Main && active_tab == 0 && self.search_query.is_empty() {
                    "ACTIVE"
                } else {
                    "IDLE"
                },
                doing_now: format!("{} sections loaded", self.sections.row_count()),
                ram_bytes: home_ram.max(4096),
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "InstalledTab (kept in memory)".to_string(),
                what_it_does: "Installed applications list and filter state".to_string(),
                status: if view == AppView::Main && active_tab == 2 {
                    "ACTIVE"
                } else {
                    "IDLE"
                },
                doing_now: format!("{} installed packages cached", self.installed_all.len()),
                ram_bytes: installed_ram.max(4096),
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "SearchView (kept in memory)".to_string(),
                what_it_does: "Search query results and pagination state".to_string(),
                status: if view == AppView::Main && !self.search_query.is_empty() {
                    "ACTIVE"
                } else {
                    "IDLE"
                },
                doing_now: if self.search_query.is_empty() {
                    "Idle, no active search".to_string()
                } else {
                    format!("Showing {} results for \"{}\"", self.search.row_count(), self.search_query)
                },
                ram_bytes: search_ram.max(4096),
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "UpdateTab (kept in memory)".to_string(),
                what_it_does: "Pending system/package updates list".to_string(),
                status: if view == AppView::Main && active_tab == 1 {
                    "ACTIVE"
                } else {
                    "IDLE"
                },
                doing_now: format!("{} updates listed", self.updates.row_count()),
                ram_bytes: updates_ram.max(4096),
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "DetailsView (kept in memory)".to_string(),
                what_it_does: "Package details, dependency breakdown, and suggestions".to_string(),
                status: if view == AppView::Details { "ACTIVE" } else { "IDLE" },
                doing_now: self
                    .current
                    .as_ref()
                    .map(|p| format!("Viewing {}", p.name))
                    .unwrap_or_else(|| "No package open".to_string()),
                ram_bytes: details_ram,
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "BrowseView & Taxonomy Cache".to_string(),
                what_it_does: "Categories, groups, and repositories browser".to_string(),
                status: if view == AppView::Browse { "ACTIVE" } else { "IDLE" },
                doing_now: format!(
                    "{} taxonomy sections cached",
                    self.taxonomy_sections.len()
                ),
                ram_bytes: (browse_ram + taxonomy_ram).max(4096),
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: format!("Package Engine ({})", self.active_engine_id),
                what_it_does: "Queries package databases and runs install/remove/update transactions".to_string(),
                status: "IDLE",
                doing_now: "Waiting for package queries or transactions".to_string(),
                ram_bytes: 2 * 1024 * 1024,
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "Navigation History & Console Buffer".to_string(),
                what_it_does: "Back/Forward navigation stacks and transaction console output".to_string(),
                status: "IDLE",
                doing_now: format!(
                    "{} back entries, {} forward entries",
                    self.history.len(),
                    self.forward.len()
                ),
                ram_bytes: ((self.history.len() + self.forward.len()) as u64 * pkg_bytes) + 16 * 1024,
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "Interactive Script Engine".to_string(),
                what_it_does: "Executes add-on setup scripts and interactive prompts".to_string(),
                status: if self.script_running { "ACTIVE" } else { "IDLE" },
                doing_now: if self.script_running {
                    "Running interactive script".to_string()
                } else {
                    "No script running".to_string()
                },
                ram_bytes: if self.script_running { 512 * 1024 } else { 8 * 1024 },
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "SettingsView & Config Manager".to_string(),
                what_it_does: "Reads and persists ~/.config/tux-store/config.json".to_string(),
                status: if view == AppView::Settings { "ACTIVE" } else { "IDLE" },
                doing_now: if view == AppView::Settings {
                    "Displayed on screen".to_string()
                } else {
                    "Idle".to_string()
                },
                ram_bytes: 16 * 1024,
                estimated: true,
                source: None,
            },
            AppPartSnapshot {
                name: "Log System".to_string(),
                what_it_does: "Collects 1-second snapshots and appends entries to tuxstore_log.txt".to_string(),
                status: "ACTIVE",
                doing_now: "Collecting and writing 1-second diagnostic snapshot".to_string(),
                ram_bytes: 256 * 1024,
                estimated: true,
                source: None,
            },
        ]
    }
}
