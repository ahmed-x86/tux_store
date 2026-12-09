# Package Engine Layer (`tux-prime-package-manager` & `tux-abi::package_engine`)

Files: `crates/tux-prime-package-manager/src/lib.rs`, `crates/tux-abi/src/package_engine.rs`

`tux-prime-package-manager` is the **single unified middle layer** between Tux Store's application/bus crates (`tux-ui`, `tux-search`, `tux-install`, `tux-store`, `tux-script`, `tux-thumbnail`) and the four concrete package-manager backends (`tux-pacman`, `tux-libalpm`, `tux-apt`, `tux-dnf`).

The `PackageEngine` trait and its shared DTOs live in `tux-abi::package_engine` (so backend crates depend only on `tux-abi`, avoiding circular Cargo dependencies) and are re-exported at the root of `tux-prime-package-manager`, which also owns host detection and engine construction (`detect()`, `detect_with_notice()`, `detect_engine()`, `detect_engine_with_notice()`, `build_engine()`, `manager_present()`).

## Boundary rule

- **Inside each backend crate:** command construction (`pacman`, `apt-get`, `dpkg`, `dnf`, `rpm`), elevation (`pkexec` + optional `script` pty wrapper), output/error parsing, local DB readers, version comparison (`vercmp` / `rpmvercmp`), and `ProgressTracker` line parsing are **strictly private implementation details** of that backend.
- **Outside the backend crates:** `tux-ui`, `tux-search`, `tux-install`, `tux-script`, and `tux-thumbnail` call only `tux-prime-package-manager` / `PackageEngine` and never branch on `BackendKind` (`if backend == …` / `match backend`) or link `tux-pacman` / `tux-apt` / `tux-dnf` / `tux-libalpm` directly.
- **UI metadata comes from the engine:** Settings engine options (`available_engines()`), console title, taxonomy source labels, no-plan messages, local package extensions (`.pkg.tar.*`, `.rpm`, `.deb`), and web URLs (`package_url()`) are all provided by `PackageEngine::ui_metadata()` and `PackageEngine::package_url()`.

## Shared boundary types

| Type | Role |
|---|---|
| `Weights` | `HashMap<String, u64>` mapping package name → installed size (bytes) from `DetailsReady` |
| `TxEvent` | `Output(String)` or `Progress(f64)` streamed from a running transaction |
| `TxEmitter` | `Arc<dyn Fn(TxEvent) + Send + Sync>` thread-safe event sink |
| `OperationHandle` | Wraps either a spawned `JoinHandle<i32>` (`spawned`) or an immediate exit code (`finished`), exposing `wait(self) -> i32` |
| `LocalPackageInfo` | `{ package, details, reinstall }` returned by `local_package` |
| `TaxonomyPackages` | `{ kind, id, title, subtitle, packages }` returned by `taxonomy_packages` |
| `EngineOption` | `{ id, label, description }` selectable in Settings > Package Engine for the detected distro |
| `TaxonomySourceLabels` | `{ categories, groups, repositories }` source descriptions for Browse headers |
| `BackendUiMeta` | `{ console_title, taxonomy_source_labels, no_plan_message, meta_remove_hint, local_pkg_extensions, required_modules_hint }` |
| `AddonsOnlyEngine` | Built-in `PackageEngine` for `Zypper`, `Nix` (`Capabilities::ADDONS_ONLY`) and `None` (`Capabilities::NONE`) |

## `PackageEngine` methods

| Group | Methods | Notes |
|---|---|---|
| Identity & settings | `kind()`, `display_name()`, `is_available_on_this_system()`, `capabilities()`, `available_engines()`, `active_engine_id()`, `set_sub_engine(engine)`, `set_engine_by_id(id)`, `invalidate_caches()` | `available_engines()` returns only engines valid on the detected distro; `set_sub_engine` switches `Direct` ↔ `Libalpm` on Arch |
| UI presentation | `ui_metadata()`, `package_url(repo, name)` | Keeps console titles, source labels, AUR filtering, and package web links out of `tux-ui` |
| Queries | `search(query)`, `packages_by_name(names)`, `exact(name)`, `details(name)`, `local_package(path)`, `is_valid_local_package(path)`, `installed_list()`, `installed_names()`, `updates()`, `downgrade_check()` | `is_valid_local_package` checks backend-specific extensions (`.pkg.tar.*`, `.deb`, `.rpm`) |
| Taxonomy | `list_categories()`, `list_groups()`, `list_repositories()`, `repositories()`, `groups()`, `taxonomy()`, `taxonomy_section(kind)`, `taxonomy_packages(kind, id)` | Engines own any internal taxonomy caches, cleared by `invalidate_caches()` |
| Transactions | `install(name, weights, emit)`, `install_file(path, weights, emit)`, `remove(name, mode, emit)`, `system_upgrade(emit)`, `system_downgrade(emit)`, `downgrade(packages, emit)`, `run_operation(op, weights, emit)` | Each returns an `OperationHandle` whose `wait()` returns the exit code (`0` = success) |

Every `Package` row carries `installed_version` and `update_available`. Whenever a
query has both a repository candidate and a local version (search, `exact` /
`packages_by_name`, taxonomy and the installed lists that have sync metadata),
the engine compares them with its native version rules (`vercmp` for
pacman/libalpm, Debian comparison for APT, `rpmvercmp` for DNF). Only a strictly
newer repository version sets the flag; a row built from local data alone leaves
it `false`. The UI renders the page's **Update** action from the flag and
publishes the same single-package `InstallRequested` used for installs, which
the engine resolves as an upgrade. Opening a page asks for the engine's exact
row, so the page gets the authoritative flag even when the list row had none. No
caller derives updates from the `Updates` list or compares versions itself.

## Implementations

| Crate | Type | `BackendKind` | Notes |
|---|---|---|---|
| `tux-pacman` | `PacmanEngine` | `Pacman` | Reference CLI implementation (`pacman`, `/var/lib/pacman`, `tux_pacman::progress::ProgressTracker`) |
| `tux-libalpm` | `ArchEngine` | `Pacman` / `Libalpm` | Switches between `PacmanEngine` (`Direct`) and in-process `libalpm` + privileged helper (`--engine-transaction`) |
| `tux-apt` | `AptEngine` | `Apt` | `apt-cache` / `apt-get` / `dpkg`, `/var/lib/dpkg/status`, `/etc/apt/sources.list*`, section groups, AppStream categories, `tux_apt::progress::ProgressTracker` |
| `tux-dnf` | `DnfEngine` | `Dnf` | `dnf` (DNF4 & DNF5) / `rpm`, comps groups, `/etc/yum.repos.d/*.repo`, AppStream categories, `rpmvercmp`, `tux_dnf::progress::ProgressTracker` |
| `tux-prime-package-manager` | `AddonsOnlyEngine` | `Zypper`, `Nix`, `None` | Empty package answers; standalone scripts still work via `tux-search`'s catalog |

## Adding a new backend

1. Create `crates/tux-<manager>` depending only on `tux-abi` (and `tux-appstream` if using AppStream categories).
2. Keep all command invocation, output/error parsing, and `ProgressTracker` private inside that crate.
3. Implement `PackageEngine` for `<Manager>Engine`.
4. Add one detection/construction arm in `crates/tux-prime-package-manager/src/lib.rs` (`build_engine` + `detect_automatic` / `manager_present`). Do not add backend branches to `tux-ui`, `tux-search`, or `tux-install`.
