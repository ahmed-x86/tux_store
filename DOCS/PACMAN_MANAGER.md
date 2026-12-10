# Pacman Layer (`tux-pacman` + `tux-search`)

Files: `crates/tux-pacman/src/{runner,info,localdb,queries}.rs`, `crates/tux-search/src/{lib,catalog,normalize}.rs`

`tux-pacman` is a plain library (no bus, no FFI) so it can be unit-tested; `tux-search` is the module that turns bus requests into calls on it. Everything here is **read-only**: it only asks pacman questions.

## Backend layer

`tux-abi::backend` holds the data-only `Backend`, `BackendKind`, `Capabilities`
and `Feature` types; `tux-prime-package-manager` detects the active manager
(`TUX_BACKEND` overrides it, otherwise `/var/lib/pacman`/`pacman`, `apt`, `dnf`,
`zypper`, `nix` are checked in that order via each backend's
`is_available_on_this_system()`). The UI reads `Backend`, `Capabilities`, and
`BackendUiMeta` and never runs pacman. `tux-search`, `tux-install` and
`tux-thumbnail` check the active backend before answering and reply
`Message::Unsupported{backend, feature}` when a request is not supported.
Pacman and libalpm expose the full capability set; **apt is a real backend
too**: `Capabilities::APT` supports search, details, install, remove, updates,
system_upgrade, installed_list, taxonomy_repositories, taxonomy_groups (APT
sections), categories and addons, with downgrades disabled (see
[APT_SYSTEM.md](APT_SYSTEM.md)). **dnf is a real backend too**:
`Capabilities::DNF` supports the full surface, including comps groups and
downgrades (see [DNF_SYSTEM.md](DNF_SYSTEM.md)). zypper and nix are recognised
but have no package adapter: they expose only `Feature::Addons`, so the store
shows standalone script add-ons and no package results (see
[SCRIPTS_SYSTEM.md](SCRIPTS_SYSTEM.md#package-managers) for the
`package_manager` field that decides which scripts appear). All pacman/libalpm
code stays in `tux-pacman`/`tux-libalpm`; all apt code stays in `tux-apt`; all
dnf code stays in `tux-dnf`, and `tux-prime-package-manager` routes
`PackageEngine` calls without leaking backend specifics to the UI.

`TUX_BACKEND` is validated: an override naming a manager that has neither an
executable nor a database is refused with one non-blocking `Message::Notice`
that is written to the log, and automatic detection takes over (e.g.
`TUX_BACKEND=pacman` on Ubuntu → "pacman is not available on this machine;
detecting automatically"). A detected manager without an adapter logs a second
short notice and runs in add-ons-only mode.

The `alpm` dependency is behind the `libalpm` Cargo feature (default on for
Arch, off for `cargo build --no-default-features`). Without it the Direct
engine is the only engine and no binary links `libalpm.so`. The Direct
downgrade detector uses `tux_pacman::vercmp`, a pure-Rust port of pacman's
version comparison, so it works without libalpm too. See
[PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md).

## `runner.rs`

`run(program, args, timeout) -> Captured { stdout, stderr, code, timed_out }`

- Forces `LC_ALL=C` so output is always English and parseable.
- stdout and stderr are drained on separate threads, so a chatty process can never deadlock on a full pipe.
- The child is polled with an adaptive sleep (1 ms doubling to 20 ms) and **killed when the timeout expires**.
- `in_path(name)` checks `$PATH` for an executable.

## `localdb.rs` — the local database, read directly

`/var/lib/pacman/local/<name>-<version>-<release>/desc` (override with `TUX_PACMAN_DBPATH`).

- `installed_names()` is one `readdir`; the package name is everything before the last two dashes of the directory name.
- `read_all()` / `read_one()` parse `desc` for `%VERSION%`, `%DESC%`, `%SIZE%` and `%REASON%` (`1` = installed as a dependency, absent = explicit).

This replaces `pacman -Q` calls entirely: the local database is read directly in Rust.

## `info.rs`

`parse_info()` splits `pacman -Si/-Qi` output into one `key → value` map per package. Indented continuation lines are joined with a space. `parse_size("12.34 MiB")` returns bytes (`B`, `KiB`, `MiB`, `GiB`, `TiB`).

## `queries.rs`

| Function | pacman calls | Notes |
|---|---|---|
| `packages_by_name(names)` | one `-Si -- …` | one result per requested name, in order; unknown names become an `aur` stub (or the local data when installed) |
| `exact(name)` | via the above | |
| `search(query, limit)` | one `-Ss -- <words>` | see below |
| `details(name)` | `-Sp --print-format "%n\|%s"`, then one `-Si` for the planned packages | see below |
| `installed_packages()` | one `-Sl` (repo labels) + local db | explicit packages only, sorted |
| `updates()` | `checkupdates`, or `pacman -Qu` when pacman-contrib is missing | |
| `sync_versions()` | one `-Sl` | `name → (repo, version)`, first repository wins; feeds downgrade detection |

Timeouts: info 10 s, plan 20 s, search 8 s, `-Sl` 15 s, `checkupdates` 60 s.

### Search

- Each word is escaped for pacman's POSIX regex engine (a package name such as `c++` is handled correctly), and `--` stops a query like `-x` from being read as an option.
- A result is kept only if the **normalised name** (Arabic variants folded, lower-case, without spaces, `-`, `_`, `.`) contains the normalised query — the same rule used by add-on script search.
- For a query containing Arabic, a normalised **description** match is accepted too (`pacman -Ss` already searched descriptions; the parser used to keep names only).
- Results are de-duplicated and ranked: exact match, then prefix match, then shorter names first. The cap is **200** (an earlier limit of 60 *before* ranking was removed); the UI paginates.
- The `installed` flag comes from the local database, not from `[installed]` in the output.

Arabic folding is shared with the libalpm engine and the add-on catalog. See
[ARABIC_SEARCH.md](ARABIC_SEARCH.md) for the mapping, the search key and the
exact fallback rules.

### Details

1. `pacman -Sp --print-format "%n|%s" -- <pkg>` runs pacman's real resolver and returns the plan (names + download sizes).
2. If the plan is empty (foreign/AUR package) the details fall back to the size recorded in the local db and `plan_ok = false`.
3. One `pacman -Si -- <all planned>` supplies the installed size of every planned package.
4. For each planned package: add to `total_installed`; if it is **not** installed also add to `total_download` and `net_upgrade`; the target itself becomes `app_size`; other packages become dependencies, split into `installed_deps` / `new_deps`.
5. Dependencies are sorted installed-first (stable).

That is 2 processes instead of 4 (`-Si`, `-Sp`, `-Q`, `-Si`).

**Meta packages.** A package with `Installed Size = 0` and a non-empty direct
`Depends On` is dependency-only (`base-devel`, `base`, `plasma-meta`…); the
`-meta` suffix is only a hint, not a requirement. `tux-pacman::info`
implements the rule once (`is_meta` / `is_meta_from_parts`) and `direct_dep_names`
strips version constraints such as `glibc>=2.27`. Both engines call it, so
Direct and Libalpm answer identically. For a meta package the plan is resolved
from its members in **one** batched `-Sp` (or one libalpm transaction):
installed meta packages use the local db's `%DEPENDS%` for detection, then a
batched `-Si -- <members>` supplies the member rows. Ordinary pages do not
pay for any of this. See `DOCS/all_pacman_command_used.md#11-meta-packages-vs-package-groups`.

### Updates

`checkupdates` (from `pacman-contrib`) syncs a private copy of the databases without root and cannot cause a partial upgrade, so it is preferred. Its exit code 2 means "no updates". The fallback `pacman -Qu` only reports what the last sync already knows (exit 1 = none).

## `tux-search` (the module)

- **Catalog** — see [ADDONS_SYSTEM.md](ADDONS_SYSTEM.md) and [Home_Page_Categorization.md](Home_Page_Categorization.md).
- **One thread per request.** Searches carry a generation number: if a newer search started, the older one does not publish its results.
- **Home cache** — built once with a single `-Si` for the whole curated list; later requests only refresh the installed flags.
- **Details cache** — up to 32 entries, 60 s TTL.
- **Downgrade check** — `DowngradeCheckRequested` runs `tux_libalpm::downgrades()` on a worker and answers `DowngradeCheckReady{packages, error}`. See [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).
- Both caches are dropped when `OperationFinished` is heard.
