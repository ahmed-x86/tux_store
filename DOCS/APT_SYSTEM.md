# apt support (Debian, Ubuntu, Mint, Pop!_OS)

> Arabic version: [DOCS_AR/APT_SYSTEM.md](../DOCS_AR/APT_SYSTEM.md).
> Full command/data audit: [all_apt_command_used.md](all_apt_command_used.md).

Tux Store treats apt/dpkg as a first-class backend, next to pacman/libalpm.
Nothing about apt is hard-coded in the UI: the store reads `Backend` and
`Capabilities` and dispatches to the `tux-apt` adapter.

## What works

- Search and package details (dependency and size plan) via `apt-cache` and
  `apt-get -s install`.
- Install, remove (five modes), and system upgrade via `apt-get` / `dpkg` on a
  pty, with a live progress bar, using `pkexec` when not root.
- Updates list (`apt-get -s upgrade`) and Installed list (read directly from
  `/var/lib/dpkg/status`).
- Repositories, read from `/etc/apt/sources.list` and
  `/etc/apt/sources.list.d/`, and AppStream categories.
- Add-on scripts whose `package_manager` is `apt` or `any`.
- Meta packages are recognised from their own data: `Section: metapackages`, or
  a tiny package (`Installed-Size <= 8 KiB`) with dependencies — no name list.

## What does not work yet

- **Groups** — apt has no package groups; the Groups section is hidden.
- **Downgrades** — no installed-vs-Candidate detector yet; `downgrade` is off
  in `Capabilities::APT`.
- **zypper / nix** — recognised, but still add-ons-only. dnf has its own
  adapter; see [DNF_SYSTEM.md](DNF_SYSTEM.md).
- **apt script variants** — `data/scripts/` is still pacman/`any`; only `any`
  scripts appear on apt. Receipt paths for apt are not done yet.

## Which library does the work

`libtux_apt.so` is an **optional** bus module exported by
`crates/tux-apt-module` (module name `"apt"`). It only announces that the apt
adapter is installed. The actual read-only queries and transactions run in the
`tux-apt` rlib linked into `libtux_search.so` and `libtux_install.so`; the host
loads every `libtux_*.so` opportunistically, so a pacman-only installation can
simply leave `libtux_apt.so` out.

## `TUX_BACKEND=apt`

The override is honoured only when apt is really present (`apt-get` / `apt` in
`$PATH`, or `/var/lib/dpkg/status`). Otherwise a single non-blocking notice is
shown and automatic detection takes over. With no override, detection checks
pacman first, then apt, then dnf / zypper / nix. On apt the "backend modules"
line lists `libtux_apt.so`, `libtux_search.so` and `libtux_install.so` as
optional at load time.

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

Curated names that apt cannot resolve become an `aur`-labelled stub rather than
breaking a shelf. See [PACKAGE_MODEL.md](PACKAGE_MODEL.md) for the shared type.
