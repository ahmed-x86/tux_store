# dnf support (Fedora, RHEL, CentOS Stream, Rocky, AlmaLinux)

Tux Store treats dnf/rpm as a first-class backend, next to pacman/libalpm and
apt/dpkg. Nothing about dnf is hard-coded in the UI: the store reads `Backend`
and `Capabilities` and dispatches to the `tux-dnf` adapter.

## What works

- Search and package details (dependency and size plan) via `dnf search`,
  `dnf repoquery` and `dnf install --assumeno`.
- Install, remove (five modes), system upgrade (`dnf upgrade --refresh`) and
  system downgrade (`dnf distro-sync`) on a pty, with a live progress bar,
  using `pkexec` when not root.
- Updates list (`dnf check-update`) and Installed list (`dnf repoquery
  --userinstalled` joined with `rpm -qa`).
- Repositories, read from `/etc/yum.repos.d/*.repo`, and AppStream
  categories.
- **Groups** from dnf's comps data (`dnf group list --ids` / `dnf group list`
  + `dnf group info`, supporting both DNF4 and DNF5 output formats), collapsed
  into families with `data/dnf/group-families.json`.
- Downgrades: installed packages whose local version is newer than the
  enabled-repository version (`dnf repoquery` + epoch/tilde/caret-aware
  `rpmvercmp`). `downgrade` is on in `Capabilities::DNF`.
- Add-on scripts whose `package_manager` is `dnf` or `any`.
- Meta packages are recognised from rpm data, not a name list: a package with
  real requirements whose `%{SIZE}` is at most 8 KiB, or that is a member of a
  comps group. See `is_meta_from_dnf_parts`.
- Local package files: `tux-store openpkgfile foo.rpm` and file-manager "Open
  With" validate `.rpm` via `DnfEngine::is_valid_local_package`, read the
  header with `rpm -qp`, and install via `dnf install`.
- Settings > Package Engine shows only `DNF`; no Arch/AUR filter chips or
  pacman strings are displayed.

## What does not work yet

- **No free installed-list read.** Unlike dpkg's `status` file or pacman's
  local database, the rpm world has no flat file the store can parse. Every
  installed-list refresh spawns `rpm -qa`, and the explicitly-installed subset
  spawns `dnf repoquery --userinstalled` as well.
- **Slower cold-start queries.** dnf loads and checks repository metadata on
  many invocations; a cold `dnf check-update` or the first `dnf repoquery` can
  take seconds. The adapter uses longer timeouts than pacman/apt, but the first
  page open is still noticeably slower.
- **Downgrades depend on an older build being reachable.** `dnf downgrade` can
  only select a version that is still in an enabled repository, cache or
  archive/vault repo. The detector reports candidates; it cannot make an
  unavailable old RPM appear.
- **Force-remove falls back to raw rpm.** dnf has no exact "ignore
  dependencies" switch. `RemoveMode::Force` tries `dnf remove --skip-broken`
  and then `rpm -e --nodeps`, which erases the package even if installed
  dependents still need it. The UI's warning is the only safeguard.
- **dnf-specific data is a placeholder.** `data/dnf/` ships a small set of
  Fedora package names, an empty hidden list and family labels. Curated Home
  shelves, screenshots and add-on categories still need per-distribution work.
- **Add-on scripts** still live in the shared `data/scripts/` tree; only
  scripts marked `dnf` or `any` appear. dnf-specific script variants and
  receipt paths are not done yet.
- **zypper / nix** — recognised, but still add-ons-only.

## Remove modes

The five UI flavours compose dnf/rpm commands; the exact table is in
`.agent/pacman_to_dnf.md` and implemented by `transaction::remove_script`:

| Mode | Command |
|---|---|
| Basic | `dnf remove -y -- pkg` |
| Reset | remove, then `rm -f` the `%config` files rpm listed before removal |
| Clean | remove, then `dnf autoremove -y` |
| Force | `dnf remove -y --skip-broken -- pkg` **or** `rpm -e --nodeps -- pkg` |
| Complete | remove + `dnf autoremove -y` + `%config` cleanup |

## Which crate does the work

All dnf/rpm logic lives in the single canonical crate `crates/tux-dnf/`
(`DnfEngine` implementing `PackageEngine`), routed through
`tux-prime-package-manager`. There is no separate `tux-dnf-module` or
`libtux_dnf.so` crate. The adapter is behind the `dnf` Cargo feature of
`tux-prime-package-manager` (see [BUILD_CONFIGURATION.md](BUILD_CONFIGURATION.md)).

`tux-dnf` links **no C library**: no `librpm`, no `libdnf`. Everything is a
`dnf` / `rpm` subprocess (with explicit `\n` terminators in `--qf` strings for
DNF5 compatibility, and automatic fallback when `script` is not installed) or a
plain file read, so the portable build stays free of new `NEEDED` entries.
Version comparison is a pure-Rust port of `rpmvercmp`
(`epoch:version-release`, `~`, `^`).

## `TUX_BACKEND=dnf`

The override is honoured only when dnf is really present (`dnf` or `dnf5` in
`$PATH`, or `/var/lib/rpm`). Otherwise a single non-blocking notice is logged and
automatic detection takes over. With no override, detection checks pacman
first, then apt, then dnf, then zypper / nix.

## Backend-aware data

`package_manager` (`pacman` / `apt` / `dnf` / `any`) is shared by all data
files, not just scripts; a missing field still means `pacman`. Files that need
different content live in the backend's own subfolder of `data/`, chosen by
`crates/tux-abi/src/paths.rs::for_backend`:

- `data/dnf/categories.json`, `data/dnf/hidden_packages.json`,
  `data/dnf/group-families.json`;
- `data/dnf/images/remote_images.json` and `data/dnf/images/icons/custom_icons.json`;
- screenshot manifests, e.g.
  `"packages": {"pacman": "kdenlive", "apt": "kdenlive", "dnf": "kdenlive"}`
  (`null` = no dnf name yet);
- add-on categories and special-case packages, which carry `package_manager`.

Curated names that dnf cannot resolve become an `external`-labelled stub rather
than breaking a shelf (never labelled `aur`). See
[PACKAGE_MODEL.md](PACKAGE_MODEL.md) for the shared type.
