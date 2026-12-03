# Package Engine Trait (`tux-prime-package-manager`)

File: `crates/tux-prime-package-manager/src/lib.rs`

`tux-prime-package-manager` defines `PackageEngine`, the **only** package-manager interface that `tux-search`, `tux-install`, and `tux-store --dump-taxonomy` are allowed to call. Concrete backends (`tux-pacman`, `tux-libalpm`, `tux-apt`, `tux-dnf`) implement this trait; `tux-backend` detects the active manager once at startup and constructs the matching `Box<dyn PackageEngine>`.

## Boundary rule

- **Inside each engine crate:** command construction (`pacman`, `apt-get`, `dpkg`, `dnf`, `rpm`), elevation (`pkexec` + `script`), output/error parsing, local DB readers, version comparison (`vercmp` / `rpmvercmp`), and `ProgressTracker` line parsing are **strictly private implementation details** of that engine.
- **Outside the engine crates:** `tux-search` and `tux-install` hold an `Arc<dyn PackageEngine>` (constructed from `tux_backend::detect_engine()`) and never branch on `BackendKind` (`if backend == …` / `match backend`) or link `tux-pacman` / `tux-apt` / `tux-dnf` / `tux-libalpm` directly.
- **Bus & UI unchanged:** `tux-abi::Message` wire JSON, `Capabilities`, `tux-ui`, `*.slint`, and `tux-script` are unaffected.

## Shared boundary types

| Type | Role |
|---|---|
| `Weights` | `HashMap<String, u64>` mapping package name → installed size (bytes) from `DetailsReady` |
| `TxEvent` | `Output(String)` or `Progress(f64)` streamed from a running transaction |
| `TxEmitter` | `Arc<dyn Fn(TxEvent) + Send + Sync>` thread-safe event sink |
| `OperationHandle` | Wraps either a spawned `JoinHandle<i32>` (`spawned`) or an immediate exit code (`finished`), exposing `wait(self) -> i32` |
| `LocalPackageInfo` | `{ package, details, reinstall }` returned by `local_package` |
| `TaxonomyPackages` | `{ kind, id, title, subtitle, packages }` returned by `taxonomy_packages` |
| `AddonsOnlyEngine` | Built-in `PackageEngine` for `Zypper`, `Nix` (`Capabilities::ADDONS_ONLY`) and `None` (`Capabilities::NONE`) |

## `PackageEngine` methods

| Group | Methods | Notes |
|---|---|---|
| Identity & lifecycle | `kind()`, `capabilities()`, `set_sub_engine(engine)`, `invalidate_caches()` | `set_sub_engine` handles `Direct` ↔ `Libalpm` on Arch (`None` notice on all other engines) |
| Queries | `search(query)`, `packages_by_name(names)`, `exact(name)`, `details(name)`, `local_package(path)`, `is_valid_local_package(path)`, `installed_list()`, `installed_names()`, `updates()`, `downgrade_check()` | `is_valid_local_package` checks backend-specific extensions (`.pkg.tar.*`, `.deb`, `.rpm`) |
| Taxonomy | `repositories()`, `groups()`, `taxonomy()`, `taxonomy_section(kind)`, `taxonomy_packages(kind, id)` | Engines own any internal taxonomy caches, cleared by `invalidate_caches()` |
| Transactions | `install(name, weights, emit)`, `install_file(path, weights, emit)`, `remove(name, mode, emit)`, `system_upgrade(emit)`, `system_downgrade(emit)`, `downgrade(packages, emit)`, `run_operation(op, weights, emit)` | Each returns an `OperationHandle` whose `wait()` returns the exit code (`0` = success) |

## Implementations

| Crate | Type | `BackendKind` | Notes |
|---|---|---|---|
| `tux-pacman` | `PacmanEngine` | `Pacman` | Reference CLI implementation (`pacman`, `/var/lib/pacman`, `tux_pacman::progress::ProgressTracker`) |
| `tux-libalpm` | `ArchEngine` | `Pacman` / `Libalpm` | Switches between `PacmanEngine` (`Direct`) and in-process `libalpm` + privileged helper (`--engine-transaction`) |
| `tux-apt` | `AptEngine` | `Apt` | `apt-cache` / `apt-get` / `dpkg`, `/var/lib/dpkg/status`, `/etc/apt/sources.list*`, `tux_apt::progress::ProgressTracker` |
| `tux-dnf` | `DnfEngine` | `Dnf` | `dnf` / `rpm`, comps groups, `/etc/yum.repos.d/*.repo`, `rpmvercmp`, `tux_dnf::progress::ProgressTracker` |
| `tux-prime-package-manager` | `AddonsOnlyEngine` | `Zypper`, `Nix`, `None` | Empty package answers; standalone scripts still work via `tux-search`'s catalog |

## Adding a new backend

1. Create `crates/tux-<manager>` depending on `tux-abi` and `tux-prime-package-manager` (never `tux-backend`).
2. Keep all command invocation, output/error parsing, and `ProgressTracker` private inside that crate.
3. Implement `PackageEngine` for `<Manager>Engine`.
4. Add one detection/construction arm in `crates/tux-backend/src/lib.rs` (`build_engine` + `detect_automatic` / `manager_present`). Do not add backend branches to `tux-search` or `tux-install`.
