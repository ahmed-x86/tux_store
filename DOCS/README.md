# Tux Store Documentation

Start with [ARCHITECTURE.md](ARCHITECTURE.md), then read the pages that match
what you are changing. A full Arabic translation of every page lives in
[DOCS_AR](../DOCS_AR/README.md).

## Core

| Document | What it covers |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | host executable, `.so` modules, message bus, threading, Rust↔Slint boundary |
| [BUILD_CONFIGURATION.md](BUILD_CONFIGURATION.md) ([عربي](../DOCS_AR/BUILD_CONFIGURATION.md)) | `build.sh` flags, one Cargo feature per backend, how an excluded backend is proven absent, frontend status |
| [ENGINE_FAMILIES.md](ENGINE_FAMILIES.md) ([عربي](../DOCS_AR/ENGINE_FAMILIES.md)) | ecosystem families, the engine switcher, PackageKit scaffold, secondary package managers (Flatpak/Snap) |
| [FLATPAK.md](FLATPAK.md) ([عربي](../DOCS_AR/FLATPAK.md)) | implementation blueprint for native Flatpak support in Tux Store: optional secondary manager, CLI adapter, AppStream/add-ons, permissions, EOL/replacement, bus/UI, packaging and tests |
| [ENGINE_TRAIT.md](ENGINE_TRAIT.md) | `PackageEngine` trait (`tux-prime-package-manager`), shared boundary types, engine implementations |
| [MESSAGE_BUS.md](MESSAGE_BUS.md) | every message, who sends it and who reacts |
| [PACKAGE_MODEL.md](PACKAGE_MODEL.md) | shared types in `tux-abi` and text helpers |
| [PACMAN_MANAGER.md](PACMAN_MANAGER.md) | pacman queries, search, details, installed and update lists |
| [APT_SYSTEM.md](APT_SYSTEM.md) | user-facing overview of apt support: what works, what does not, `TUX_BACKEND=apt` and backend-aware data |
| [DNF_SYSTEM.md](DNF_SYSTEM.md) | user-facing overview of dnf/rpm support (beta): what works, what does not, `TUX_BACKEND=dnf` and backend-aware data |
| [all_pacman_command_used.md](all_pacman_command_used.md) | every pacman surface, as the map for adding an adapter |
| [all_apt_command_used.md](all_apt_command_used.md) | every apt/dpkg command, file read and data file used by the apt adapter |
| [ARABIC_SEARCH.md](ARABIC_SEARCH.md) | Arabic letter folding, search keys and description matching |
| [TAXONOMY.md](TAXONOMY.md) | side menu: repositories, groups/families, AppStream categories, add-on category metadata |
| [HIDDEN_PACKAGES.md](HIDDEN_PACKAGES.md) | `hidden_packages.json` and every surface it filters |

## UI and behaviour

| Document | What it covers |
|---|---|
| [UI_LAYER.md](UI_LAYER.md) | Slint components and UI state |
| [LAZY_LOADING.md](LAZY_LOADING.md) | what loads when: viewport icons, paged lists, on-demand screenshots/covers/taxonomy |
| [MEMORY_GOVERNOR.md](MEMORY_GOVERNOR.md) ([عربي](../DOCS_AR/MEMORY_GOVERNOR.md)) | RSS budget and the caches shed under memory pressure |
| [OPEN_CLI.md](OPEN_CLI.md) | `-open-page` deep links, plus headless `--settings` / `--set` / `--clear-cache` commands |
| [Tab_Navigation.md](Tab_Navigation.md) | Home / Updates / Installed tabs |
| [Home_Page_Categorization.md](Home_Page_Categorization.md) | data-driven Home shelves |
| [SCREENSHOTS.md](SCREENSHOTS.md) | screenshot slider and `data/pacman/screenshots/` |
| [ICON_FETCHER.md](ICON_FETCHER.md) | icon pipeline and covers |
| [INSTALL_MANAGER.md](INSTALL_MANAGER.md) | install transactions and progress |
| [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md) | pre-update check, three-choice dialog and downgrade transactions |
| [Uninstall_Engine.md](Uninstall_Engine.md) | the five removal modes |
| [LOGGING.md](LOGGING.md) | log sinks |

## Content

| Document | What it covers |
|---|---|
| [ADDONS_SYSTEM.md](ADDONS_SYSTEM.md) | add-ons / language packs attached to a parent package |
| [SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md) ([عربي](SCRIPTS_SYSTEM_AR.md)) | interactive add-on packages: JSON format, `category` / `categories`, install/uninstall, receipts |
| [ADDON_REPOS.md](ADDON_REPOS.md) ([عربي](../DOCS_AR/ADDON_REPOS.md)) | add-on repositories: JSON format, membership via `repo`, and how `tux-prime-package-manager` adds them to the Repositories section |

## Project

| Document | What it covers |
|---|---|
| [CONTRIBUTING.md](CONTRIBUTING.md) | build, conventions, where to add things |
| [RELEASING.md](RELEASING.md) | release workflow: Arch package, portable tar.gz and .deb |
| [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md) ([عربي](../DOCS_AR/PORTABLE_LINUX_BUILD.md)) | why the portable build has no libalpm / newer glibc, and how it is verified |
