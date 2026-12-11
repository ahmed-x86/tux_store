# Open CLI (`-open-page` and settings commands)

`tux-store -open-page` opens a specific screen of the store at start-up. It is
a deep link, not a second command-line interface: the normal window still
opens, and every request goes through the same `State` methods and message-bus
capabilities as a mouse click. The same file documents the **headless settings
commands** (`--settings`, `--set`, …), which do not open a window at all.

```bash
tux-store -open-page search "firefox"
```

The page name is case-insensitive, and `_` / spaces are treated like `-`
(`package_details`, `Package Details` and `package-details` all work).

## Pages

| Command | Opens |
|---|---|
| `tux-store -open-page home` | Home, with the search box cleared |
| `tux-store -open-page search "firefox"` | the search results grid for `firefox` |
| `tux-store -open-page package firefox` | Firefox's package page |
| `tux-store -open-page addon nvidia-drivers-id-1` | one add-on package page, by id or title |
| `tux-store -open-page package-addons firefox` | Firefox's page, then **all its add-ons** |
| `tux-store -open-page categories` | the Categories list |
| `tux-store -open-page category artcraft` | the **ArtCraft** category's packages |
| `tux-store -open-page groups` | the Groups list |
| `tux-store -open-page group gnome` | the `gnome` group's packages |
| `tux-store -open-page repos` | the Repositories list |
| `tux-store -open-page repo core` | the `core` repository's packages |
| `tux-store -open-page updates` | the Updates tab, with a fresh check |
| `tux-store -open-page installed` | the Installed tab, with a fresh list |
| `tux-store -open-page settings` | Settings, all sections |
| `tux-store -open-page settings engine` | Settings, showing only the engine section |
| `tux-store -open-page second-settings` | Settings → Second package manager settings |
| `tux-store -open-page second-settings flatpak` | the Flatpak settings page |

`package-addons` is the screen reached by **Add-ons → View all** on a package
page. `addon` is the page of an interactive add-on package (a script), not the
add-ons attached to a distribution package.

## Names and matching

- **Packages** use their real package name (`firefox`, `base-devel`).
- **Add-ons** match the script id first (`nvidia-drivers-id-1`), then the
  title, then an id prefix and finally a title substring.
- **Categories, groups and repositories** match the id first, then the title,
  then prefixes and substrings. Matching is case-insensitive.
- A **group family** (for example GNOME) is expanded before its base group is
  opened, so `group gnome` shows packages instead of only unfolding the list.
- A category/repository/group row is opened **after** its taxonomy section
  arrives. Until then the normal list page is visible with its loading state.

## Settings sections

`settings` accepts one optional section:

| Section | Shows |
|---|---|
| `appearance` / `theme` | theme and reduce motion |
| `engine` | the engine switcher and backend message |
| `storage` / `cache` | the icon-cache row |
| `about` | the version card |
| `second` | the second-package-manager **list** (same as `second-settings`) |

Without a section, every section is shown. A compiled secondary manager id or
name (`flatpak`, `snap`, …) opens that manager's own page directly.

## Changing settings without the window

The settings live in `~/.config/tux-store/config.json` (or
`$XDG_CONFIG_HOME/tux-store/config.json`) and can be read or changed without
starting the GUI:

| Command | Does |
|---|---|
| `tux-store --settings` | print theme, reduce motion, saved/active engine and cache size |
| `tux-store --settings --json` | the same as JSON (stable keys, for scripts) |
| `tux-store --get theme` | print one value |
| `tux-store --set theme dark` | dark theme |
| `tux-store --set theme light` | light theme |
| `tux-store --set reduce-motion on` | collapse animations and stop the carousel |
| `tux-store --set reduce-motion off` | normal animations |
| `tux-store --set engine auto` | clear the saved engine; detect at every start |
| `tux-store --set engine direct` | save an engine id from `--settings` (or its label) |
| `tux-store --clear-cache` | delete `~/.cache/tux-store` (icons, covers, screenshots) |
| `tux-store --reset-settings` | restore `dark`, motion off, engine auto |

`--get` accepts `theme`, `dark`, `reduce-motion`, `engine`, `file` and
`cache-dir`. `--set` accepts `theme`, `reduce-motion` and `engine`; `_` and
spaces work where a dash is shown (`--set reduce_motion on`), and one or two
leading dashes are equivalent (`-set`).

Engine ids are checked against the engines this build offers and that are
present on the machine — the same list the Settings page shows. An unknown id
is refused and the available ids are printed, so the file can never point at an
engine that would silently fall back. `--get engine` prints the saved value, or
`auto` when nothing is saved.

These commands exit immediately and never open the window. They run before
`libtux_*.so` is loaded, so they work over SSH or without a display. A
**running** window reads the file only at start-up: restart it to see a new
theme, motion setting or engine. Clear-cache also works while the window is
open, but closing it first is safer.

## Aliases

The parser accepts the common spellings and the easy typos:

| Page | Aliases |
|---|---|
| `search` | `find` |
| `package` | `pkg`, `details`, `package-details`, `package-detelis`, `packge-details`, `packge-detelis` |
| `addon` | `add-on`, `script`, `addon-package`, `add-on-package` |
| `package-addons` | `addons`, `add-ons`, `package-addon`, `pkg-addons` |
| `categories` | `cats`, `category-list` |
| `category` | `categorie` |
| `groups` | `group-list` |
| `group` | `groupe` |
| `repos` | `repositories`, `repository-list` |
| `repo` | `repository` |
| `updates` | `update` |
| `installed` | `install` |
| `settings` | `setting`, `preferences` |
| `second-settings` | `second-package-managers`, `managers` |

## Behaviour and errors

- The command is read once, right after `State::startup()`. An unknown page, a
  missing argument or an unmatched row is logged (`TUX_LOG=info` or `warn`)
  and the window simply stays on the page it could reach.
- The new deep links do not bypass normal checks: a backend that cannot list
  categories, details or add-ons shows the same unsupported message as a
  click. Hidden packages stay hidden.
- Legacy deep links still work: `tux-store openpackage NAME`,
  `tux-store openpkgfile PATH`, and a bare local package path.
- `tux-store --help` prints the short page list; this file is the full
  reference.
- The process keeps running after the page opens (it is a GUI); close the
  window to exit.

## Implementation

- `crates/tux-ui/src/app.rs` recognises `-open-page` / `--open-page` /
  `open-page` as the first argument and passes the rest to
  `crate::cli::apply`.
- `crates/tux-ui/src/cli.rs` parses page names and aliases, then calls the
  public `State` methods (`open_search_page`, `open_browse_target`,
  `open_settings_page`, `open_addon_page`, `open_package_addons_page`, …).
- `State::open_browse_target` keeps a `pending_browse` target until the
  taxonomy answer arrives; `State::open_package_addons_page` keeps a
  `pending_addons` package until its page is current. A manual navigation
  clears both.
- Settings filtering is `MainWindow.settings-section` →
  `SettingsView.section`; the menu's own Settings row resets it to `""`.
- `crates/tux-store/src/settings_cli.rs` implements `--settings`, `--get`,
  `--set`, `--clear-cache` and `--reset-settings` before any module is loaded.
  The file format is shared with the UI through `crates/tux-abi/src/config.rs`;
  `crates/tux-ui/src/config.rs` only re-exports it.
