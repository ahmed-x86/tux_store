# Portable Linux build (tar.gz + .deb)

> Arabic: [DOCS_AR/PORTABLE_LINUX_BUILD.md](../DOCS_AR/PORTABLE_LINUX_BUILD.md).

The portables are built by the `ubuntu` job in
[`.github/workflows/release.yml`](../.github/workflows/release.yml) and by
`packaging/build-portable.sh`. The Arch `.pkg.tar.zst` is **not** affected: it
still comes from `makepkg` in `archlinux:latest` with default Cargo features.

## Why two problems happened

1. `libalpm.so.16` was a *link-time* dependency. The `alpm` crate uses
   `pkg-config`; because `tux-store`, `tux-install` and `tux-search` all link
   the `tux-libalpm` rlib, the host and those modules had a `NEEDED` entry for
   `libalpm.so.16` and could not even start without it.
2. `GLIBC_2.43` came from two math symbols in `libtux_ui.so`
   (`objdump -T libtux_ui.so | grep GLIBC_2.43` → `atan2f`, `acosf`). The
   old tarball was assembled from an Arch build (glibc 2.44), so it required a
   glibc newer than Ubuntu 24.04's 2.39.

## The choice: Cargo feature, not dlopen

`libalpm` is a compile-time dependency of four source files
(`libalpm/{config,mod,query,transaction}.rs`) with dozens of `alpm_*` calls.
A `dlopen` implementation would mean rewriting that entire API as function
pointers. Instead:

- `crates/tux-libalpm/Cargo.toml`: `default = ["libalpm"]`,
  `libalpm = ["dep:alpm"]`; `alpm` is optional.
- Root `Cargo.toml` declares `tux-libalpm` with `default-features = false` so
  dependency edges cannot silently re-enable it.
- Arch: plain `cargo build --profile dist` → feature on → byte-for-byte the
  same engine set as before.
- Ubuntu: `cargo build --profile dist --workspace --no-default-features` →
  feature off → the `libalpm` module is not compiled; only Direct remains.
- Selecting Libalpm in a build without it is ignored with a `Notice` message,
  the option is hidden in Settings, and a saved `libalpm` setting is reset to
  Direct at start-up. No crash, no missing library.

The Direct engine's downgrade detector no longer needs libalpm either:
`tux_pacman::vercmp::vercmp` is a pure-Rust port of pacman's `alpm_pkg_vercmp`
(epochs, pkgrel, numeric/alpha segments, leading zeros, `~`). Unit tests
cover those cases; it was also checked against the real `vercmp` CLI over 722
generated pairs during development.

## Why ubuntu:22.04

glibc 2.35 is the lowest baseline among currently used LTS distributions
(22.04 itself, Debian 12's 2.36, 24.04's 2.39). Building there means the
resulting binaries only require `GLIBC_2.34`/`GLIBC_2.35` symbols and run on
both older-at-runtime and newer systems. Rust is installed with `rustup` in
the container, so the toolchain is current while the C library is the old
baseline.

## What the build produces

| File | Contents |
|---|---|
| `tux-store-<version>-x86_64-linux.tar.gz` | `tux-store`, `libtux_*.so`, `data/` (with the `pacman/`, `apt/` and `dnf/` trees plus the shared `scripts/`), `LICENSE`, `README.md` — run in place |
| `tux-store_<version>_amd64.deb` | `/usr/bin`, `/usr/lib/tux-store`, `/usr/share/tux-store` (with `pacman/`, `apt/`, `dnf/`, `scripts/`), desktop file, `DEBIAN/control` |

`packaging/check-portable.sh` fails the job if any file:

- has a `NEEDED` entry for `libalpm`,
- requires a glibc symbol newer than 2.35,
- has an unresolved shared library.

## Runtime behaviour without a package adapter

`TUX_BACKEND=pacman ./tux-store` on Ubuntu does not stop or panic. The
override is validated against a real command/database; an absent manager
produces one non-blocking banner ("pacman is not available on this machine;
detecting automatically") and automatic detection takes over. On Ubuntu that
means `apt` → `Capabilities::APT` when `libtux_apt.so` is shipped alongside
the other modules (it is optional at load time); without that file the store
falls back to `ADDONS_ONLY` and lists only scripts whose `package_manager` is
`apt` or `any`. See [APT_SYSTEM.md](APT_SYSTEM.md).

On Fedora/RHEL the same tarball detects `dnf` → `Capabilities::DNF`; the
optional `libtux_dnf.so` only announces the adapter, while the actual work is
compiled into `libtux_search.so` / `libtux_install.so` and shells out to
`dnf`/`rpm` (no `librpm`/`libdnf` link, so `check-portable.sh` sees no new
`NEEDED` entries). If `libtux_dnf.so` is omitted the adapter still works; the
module is not what enables it. See [DNF_SYSTEM.md](DNF_SYSTEM.md).
