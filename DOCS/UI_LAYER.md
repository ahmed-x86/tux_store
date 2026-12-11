# UI Layer (`tux-ui`)

Files: `crates/tux-ui/ui/*.slint`, `crates/tux-ui/src/{lib,app,state,convert,console,config,links}.rs`, `build.rs`

The UI is [Slint](https://slint.dev), compiled by `slint-build` from `ui/main.slint` and included with `slint::include_modules!()`. Only items **re-exported from `main.slint`** (`export { … }`) exist on the Rust side.

## Slint files

| File | Content |
|---|---|
| `theme.slint` | `global Theme` (Catppuccin palette, `is-dark`, 14 `accents`) |
| `types.slint` | enums `AppView`, `OpPhase`, `OpKind` and all `Ui*` structs |
| `components/*.slint` | one file per shared component (34 files, listed below); each `export`s its component and imports `Theme`, `Strings`, the `Ui*` types and any sibling component it uses |
| `strings.slint` | `global Strings` — the user-visible texts |
| `metric_strip.slint` | `MetricStrip` — compact numbers row used by the details page |
| `search_view.slint` | `SearchView` — search results (uses `PackageGrid`) |
| `browse_view.slint` | `BrowseView` — repository / group / category pages |
| `home_tab.slint` | `HomeTab` — banner + one `AppRow` per section |
| `installed_tab.slint` | `InstalledTab` — filterable paginated grid |
| `update_tab.slint` | `UpdateTab` — update list + *Update all* + progress |
| `details_view.slint` | `DetailsView` + uninstall dialog |
| `addons_store.slint` | `AddonsStore` |
| `settings_view.slint` | `SettingsView` — appearance, engine, secondary managers, storage, about |
| `second_package_managers_view.slint` | `SecondManagersView` (one row per compiled-in secondary manager) and `SecondManagerPage` (that manager's page, listing its setup entries) |
| `main.slint` | `MainWindow`: navigation, search, tabs, overlays |

### `components/`

`app_card`, `app_row`, `chart_filter_pill`, `chart_row`, `compact_app_card`, `compact_package_grid`, `console_overlay`, `cover_carousel`, `dep_row`, `downgrade_dialog`, `featured_card`, `featured_row`, `filter_chip`, `gallery_arrow`, `h_scroll_bar`, `menu_row`, `meta_member_row`, `package_grid`, `pill_button`, `progress_card`, `screenshot_gallery`, `screenshot_viewer`, `script_dialog`, `script_option_card`, `search_box`, `settings_kit`, `suggestion_card`, `suggestion_list_card`, `tab_button`, `to_top_button`, `top_bar`, `top_charts_section`, `unsupported_state`, `v_scroll_bar`.

File names are the snake_case of the component name (`HScrollBar` → `h_scroll_bar.slint`). `@image-url(...)` paths in these files are relative to `components/`, hence the leading `../`. Helpers that only one component uses (`GalleryArrow`, `FeaturedCard`, `ChartRow`, `ChartFilterPill`, `ScriptOptionCard`) are exported too, so each component lives in exactly one file.

The settings screens all use `settings_kit.slint`: `SettingsPageShell` (top bar, centered column, title/subtitle), `SettingsSectionLabel`, `SettingsCard`, `SettingsRow` and `SettingsNavCard` (a whole card that is a button). That keeps the main Settings page and the secondary-package-manager pages identical without duplicating layouts.

Shared building blocks replace the original duplication: one `TopBar` (children go to the right via `@children`), one `PackageGrid` for search, installed and add-ons, one `ProgressCard` for installs, removals and every update/downgrade variant, one `HScrollBar` for every horizontal shelf.

## Shared types

```slint
UiEngineOption   { id, label, description }
UiSecondManager  { id, label, description }
UiSettingsNav    { id, manager, title, subtitle, completed, enabled }
UiPackage        { name, pretty-name, repo, version, description, installed, installed-version, update-available, icon: image, is-same-name }
UiSection        { title, packages: [UiPackage] }
UiPackageDetails { app-size-str, dependencies, installed-deps-size-str, new-deps-size-str,
                   download-size-str, installed-ratio, new-ratio, app-ratio,
                   total-download-str, total-installed-str, net-upgrade-str, is-loading, plan-ok }
UiInstallState   { phase: OpPhase, kind: OpKind, success, progress, deps-ratio, target }
UiSpecialCase    { is-special, type-name, items: [UiAddon], is-addon-for }
UiUpdate         { name, old-version, new-version }
UiDowngrade      { name, repo, local-version, repo-version, checked }
```

All sizes arrive pre-formatted and all proportions pre-computed (`convert.rs`): `.slint` files only lay things out.

`UiInstallState.target` is the package name, or `"@upgrade"` for a system upgrade, system downgrade or selected downgrade. Views show the progress card only when `target` matches what they display, so a running update does not appear on an unrelated package page.

## `MainWindow` interface

- **State properties:** `view: AppView`, `active-tab`, `search-query`, `installed-filter`, `show-console`.
- **Data properties (set from Rust):** models and strings listed in `main.slint`.
- **Callbacks (Slint → Rust):** `search-edited`, `search-submitted`, `home-clicked`, `tab-changed`, `engine-selected`, `app-clicked`, `back-clicked`, `install-clicked`, `install-file-clicked`, `update-clicked`, `remove-clicked(flag)`, `open-url`, `addon-clicked`, `view-all-addons-clicked`, `request-more-results`, `request-more-installed`, `installed-filter-edited`, `refresh-updates`, `upgrade-all`, `downgrade-continue`, `downgrade-all`, `downgrade-selected`, `downgrade-cancel`, `downgrade-toggle(i)`, `cover-prev/next/clicked`, `theme-changed`, `reduce-motion-changed`, `clear-icon-cache`.
- `copy-text(string)` — a public function that copies through a hidden read-only `TextInput` (`select-all()` + `copy()`), which works on X11 and Wayland without extra dependencies.

## Rust side

### `state.rs`
`State` owns every model and cache for the UI thread: icon map, section/search/installed/add-on/suggestion models, covers, history, last details, console buffer. `State::handle(Message)` is the only place bus results are applied. Highlights:

- **Stale answers are dropped:** search results carry their query; details/add-ons check that the package is still the current one.
- **Screenshots:** `open_package` clears the `screenshots` model and publishes `ScreenshotsRequested`; `on_screenshots` loads the files and replaces the model (`current-screenshots`, `[image]`). Screenshots are requested only here, never in the background. `ScreenshotGallery` (`components/screenshot_gallery.slint`) is the slider: a Flickable, two arrows, an `HScrollBar`.
- **Icons are viewport-driven:** `request_icons` publishes one `IconRequested` per package ever; `on_icon` loads the file once, caches the `Image`, and patches every model row with that name. Grids and shelves report their visible index range through `*-icons-needed` callbacks (Home sends its shelf row too), and side-menu rows report their own icon key through `browse-icon-needed`. Nothing off screen is requested. After the cache is cleared, `icon-refresh-tick` makes the visible cards ask again.
- **Taxonomy on demand:** the UI no longer sends `TaxonomyRequested` at start-up. `request_taxonomy(kind)` sends `TaxonomySectionRequested` the first time a side-menu page opens and caches each `kind` separately; changing engine or a finished operation clears that cache.
- **Covers on demand:** `CoversReady` lists covers from disk (remote ones with no pictures yet). `show_cover` decodes only the visible cover; if it has no local pictures it publishes `CoverImagesRequested` and `on_cover_images` merges the answer.
- **Secondary package managers:** `State::new` fills `second-managers` from `second_package_manager_infos()`. `SettingsView` renders the **Second package manager settings** card only while that list is non-empty; the card opens `SecondManagersView`, a row opens that manager's `SecondManagerPage`, and Back walks page → list → Settings → Home. The manager id/title are held in `second-manager-id` / `second-manager-title`. The page's cards come from `[UiSettingsNav]`, already evaluated by `settings_nav.rs`: each entry is a rule list over the active backend and the target add-on's install record, so a rule can hide the card, show it with a **Completed** badge (then clicking does nothing), or point it at a different setup page. The Flatpak page ships **Set up Flatpak**, which resolves to `flatpak-setup-id-1` (Arch), `flatpak-setup-dnf-id-1` (dnf) or `flatpak-setup-apt-id-1` (apt); it has no Completed rule yet so it stays clickable. Clicking opens that add-on's normal page, and Back returns to the settings page the entry was opened from.
- **Notices are log-only:** missing engines, invalid `TUX_BACKEND` overrides and detected managers without an adapter are written to the log (`[ui] …`); no banner is drawn above Home.
- **Lazy stats:** set `TUX_LAZY_STATS=1` to log counters on exit (icons loaded/requested, packages materialized, screenshots, covers, taxonomy sections, operations). See [LAZY_LOADING.md](LAZY_LOADING.md).
- **Pagination:** `Paged` (35 search results first, then 20 per click; installed 60, then 60).
- **Navigation history:** opening a package from a suggestion or add-on pushes the current one; *Back* pops it, and returns to Main when empty.
- **Suggestions:** up to 8, preferring packages of the same Home section.
- **Operations:** `begin_operation` refuses to start while one is running; on success the *installed* flag is patched in all lists.
- **Updating one package:** opening any package page also asks for the engine's exact row. The page shows **Update** only when the backend's `update_available` flag is set, next to the normal **Remove**; `update_current` publishes `InstallRequested` (single-package installs upgrade), tags progress `OpKind::Update`, and after success asks for the exact row and the Updates list again. The UI copies `installed-version` / `update-available`; it never compares versions or derives them from `UpdatesReady`. Exact answers requested for a page that has since been left are dropped instead of reopening it.
- **Downgrade dialog:** *Update all* first publishes `DowngradeCheckRequested`. `on_downgrade_check` either starts a normal update (nothing found, or the check failed) or opens `DowngradeDialog` with every `UiDowngrade` row checked. The choice view maps to `downgrade_continue`, `downgrade_all` and `downgrade_selecting`; the selection view toggles rows, updates `downgrade_selected_count`, and publishes `DowngradeRequested` with the checked names. See [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).

### `app.rs`
Creates the window, loads the saved theme, binds models, installs the state, wires callbacks, starts two timers and runs the event loop. Search typing is **debounced 250 ms**; Enter searches immediately. `tux-store openpackage <name>` is read here from `std::args()` and published as `ExactRequested`. `tux-store -open-page PAGE [ARG]` is handed to `cli.rs`, which calls the same `State` methods as clicks; see [OPEN_CLI.md](OPEN_CLI.md).

### `console.rs`
`ConsoleBuffer` interprets `\r` as "rewind to line start" so a progress bar occupies one line; strips ANSI; caps at 200 000 bytes (drops the oldest half at a line boundary). The state copies it into Slint at most every **100 ms**.

### `config.rs`, `links.rs`
Config is `~/.config/tux-store/config.json` (`{"dark": true, "engine": ..., "reduce_motion": false}`). The format and load/save helpers are `tux_abi::config` (this file only re-exports them) so the headless `tux-store --set …` commands write exactly what the Settings page writes; see [OPEN_CLI.md](OPEN_CLI.md). `engine` stores the selected engine id (e.g. `"direct"`, `"libalpm"`, `"dnf"`, `"apt"`) and is validated against the options returned by `family_engine_options()` on startup so non-Arch systems never fall back to `"direct"`. `links::package_url(repo, name)` delegates to `tux_prime_package_manager::detect_engine().package_url(repo, name)` and opens it with `xdg-open` (reaping the child).

### Backend decoupling (`Settings`, `Browse`, `Installed`, `Console`)
- `SettingsView` renders `engine-options: [UiEngineOption]` built by `family_engine_options()` — the engine's own `available_engines()` plus compiled-in, selectable alternatives of the same family. The switcher is hidden unless `switcher_visible()` is true (Arch: `Direct pacman` / `libalpm`; Fedora: `DNF` only; Debian/Ubuntu: `APT` only).
- `Strings.console-title`, `Strings.no-install-plan`, `Strings.meta-remove-note`, `required-modules`, and Browse source labels (`from AppStream`, `from dnf groups`, `from yum.repos.d`, `from sources.list`, etc.) are populated from `PackageEngine::ui_metadata()`. The Installed tab's `All` / `Add-ons` / `Non add-ons` chips filter in Rust (`set_installed_type_filter`): an installed add-on is a script package (`repo == "script"`), everything else is a regular package.
- `DetailsView` uninstall options emit backend-agnostic mode keys (`"basic"`, `"reset"`, `"clean"`, `"force"`, `"complete"`).

## Opening a local package file

Right-click a local package file (`.pkg.tar.*`, `.rpm`, `.deb`) → *Open With → Tux Store* (the `.desktop` entry
accepts `%f` and declares the `application/x-alpm-package` MIME type shipped in
`packaging/tux-store-mime.xml`). The CLI also accepts `tux-store openpkgfile
PATH` or a bare local package path validated by `PackageEngine::is_valid_local_package`.
`State::open_local_file` puts a placeholder page on screen
and publishes `LocalPackageRequested`. The search module answers with
`LocalPackageReady` (via `PackageEngine::local_package`) and `DetailsView` shows the
name, version, description and installed size, a "Local package file" badge, and
an Install (or Reinstall) button that publishes `InstallFileRequested`. Progress
reuses `ProgressCard` (target = package name) and the console. Screenshots,
Dependencies and Add-ons are hidden; errors are shown on the page. The page is
offered whenever the active backend supports `Details` and `install = true`;
otherwise a "not supported yet" message is shown.

## Theming

`Theme` is a global with `is-dark`; every colour is a property that switches on it. Colours in `.slint` files should reference `Theme.*`; the progress bars use `Theme.progress-*`, the gradient start is `Theme.scrim-clear` and the cover-carousel arrows use `Theme.overlay-button` / `Theme.overlay-button-hover`. No literal colour is left outside `theme.slint`; keep it that way.

## Slint notes (for the version in use)

- `Flickable` uses `content-width`, `content-height`, `content-x` (the `viewport-*` names are deprecated and rejected by the build).
- A layout whose padding depends on `parent.width` while its Flickable's size depends on the layout creates a binding loop; use the outer component's `root.width` instead (see `settings_view.slint`).
- Enum values inside expressions must be qualified (`MouseCursor.pointer`).
