# apt support (Debian, Ubuntu, Mint, Pop!_OS)

> Arabic version: [DOCS_AR/APT_SYSTEM.md](../DOCS_AR/APT_SYSTEM.md).
> Full command/data audit: [all_apt_command_used.md](all_apt_command_used.md).

Tux Store treats apt/dpkg as a first-class backend, next to pacman/libalpm and dnf/rpm.
Nothing about apt is hard-coded in the UI: `tux-prime-package-manager` detects apt on the host and routes all `PackageEngine` calls to the single `crates/tux-apt` backend crate.

## What works

- Search and package details (dependency and size plan) via `apt-cache` and
  `apt-get -s install`.
- Install, remove (five modes), and system upgrade via `apt-get` / `dpkg`
  (wrapped in `script` when present, or directly via `pkexec env ...`), with a
  live progress bar.
- Updates list (`apt-get -s upgrade`) and Installed list (read directly from
  `/var/lib/dpkg/status`).
- Repositories, read from `/etc/apt/sources.list` and `/etc/apt/sources.list.d/`
  with package listings from `/var/lib/apt/lists/*_Packages`.
- **Categories** from AppStream catalogs joined with `apt-cache pkgnames` and
  installed packages.
- **Groups** from APT `Section:` metadata (`/var/lib/apt/lists/*_Packages` +
  `/var/lib/dpkg/status`).
- Add-on scripts whose `package_manager` is `apt` or `any`.
- Meta packages are recognised from their own data: `Section: metapackages`, or
  a tiny package (`Installed-Size <= 8 KiB`) with dependencies — no name list.
- Settings > Package Engine shows only `APT`; no Arch/AUR filter chips or
  pacman strings are displayed.

## What does not work yet

- **Downgrades** — no installed-vs-Candidate detector yet; `downgrade` is off
  in `Capabilities::APT`.
- **zypper / nix** — recognised, but still add-ons-only. dnf has its own
  adapter; see [DNF_SYSTEM.md](DNF_SYSTEM.md).

## Which crate does the work

All apt/dpkg logic lives in the single canonical crate `crates/tux-apt/`
(`AptEngine` implementing `PackageEngine`), linked through
`tux-prime-package-manager`. There is no separate `tux-apt-module` or
`libtux_apt.so` crate. The adapter is behind the `apt` Cargo feature of
`tux-prime-package-manager` (see [BUILD_CONFIGURATION.md](BUILD_CONFIGURATION.md)).

## `TUX_BACKEND=apt`

The override is honoured only when apt is really present (`apt-get` / `apt` in
`$PATH`, or `/var/lib/dpkg/status`). Otherwise a single non-blocking notice is
logged and automatic detection takes over. With no override, detection checks
pacman first, then apt, then dnf / zypper / nix.

## Backend-aware data

`package_manager` (`pacman` / `apt` / `dnf` / `any`) is shared by all data
files, not just scripts; a missing field still means `pacman`. Files that need
different content live in the backend's own subfolder of `data/`, chosen by
`crates/tux-abi/src/paths.rs::for_backend`:

- `data/apt/categories.json`, `data/apt/hidden_packages.json`,
  `data/apt/group-families.json`;
- `data/apt/images/remote_images.json` and
  `data/apt/images/icons/custom_icons.json`;
- screenshot manifests, e.g.
  `"packages": {"pacman": "kdenlive", "apt": null}` (`null` = no apt name yet);
- add-on categories and special-case packages, which carry `package_manager`.

Curated names that apt cannot resolve become an `external`-labelled stub rather
than breaking a shelf (never labelled `aur`). See
[PACKAGE_MODEL.md](PACKAGE_MODEL.md) for the shared type.
