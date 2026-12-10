# Releasing

File: `.github/workflows/release.yml`

The release is built in **three independent containers** and published by a
fourth job:

| Job | Container | Artifacts |
|---|---|---|
| `arch` | `archlinux:latest` | `tux-store-<version>-1-x86_64.pkg.tar.zst` only — unchanged `makepkg` + `packaging/PKGBUILD` behaviour |
| `ubuntu` | `ubuntu:22.04` | `tux-store-<version>-x86_64-linux.tar.gz` (same name/pattern as before) and `tux-store_<version>_amd64.deb` |
| `fedora` | `fedora:latest` | `tux-store-<version>-1.x86_64.rpm` — built by `rpmbuild` from `packaging/tux-store.spec` via `packaging/build-rpm.sh` |
| `release` | `ubuntu-latest` | downloads all three, writes `SHA256SUMS`, publishes the GitHub Release |

All three build artifacts include every `libtux_*.so` (`libtux_ui.so`,
`libtux_search.so`, `libtux_install.so`, `libtux_thumbnail.so`,
and `libtux_script.so`; `tux-libalpm` is an rlib only). The `tux-apt` and `tux-dnf`
backends are compiled directly into `tux-prime-package-manager` as rlibs (there
are no separate `libtux_apt.so` or `libtux_dnf.so` modules).

The `.rpm` is built in the `fedora` container the same way the Arch job is
built in `archlinux:latest` (a native, in-distro build with the full toolchain
available), but using the same `--no-default-features` flags as the portable
build: no `libalpm` engine, and nothing links `libdnf` or `librpm` (the dnf
adapter shells out to `dnf`/`rpm`), so the RPM runs on the RHEL-family
systems (Fedora, RHEL, CentOS Stream, Rocky, AlmaLinux) with `dnf` and `rpm`
already present. Its layout matches the module loader:
`/usr/bin/tux-store` finds the modules in `/usr/lib/tux-store` (the
`<exe>/../lib/tux-store` probe) and the data trees in `/usr/share/tux-store`.

The portable tarball and the `.deb` both come from the **Ubuntu 22.04** build
(`glibc 2.35` baseline). That build uses
`cargo build --profile dist --workspace --no-default-features`:

- the `libalpm` Cargo feature is **off**, so neither `tux-store` nor any
  `libtux_*.so` has a `NEEDED` entry for `libalpm.so`;
- only the Direct engine is compiled in; the Libalpm choice is hidden and a
  saved `libalpm` setting falls back to Direct with a small notice in the log;
- no symbol newer than `GLIBC_2.35` is referenced (the old `GLIBC_2.43`
  `atan2f` / `acosf` requirements came from an Arch-built `libtux_ui.so`);
- with apt present the store uses the `tux-apt` backend via
  `tux-prime-package-manager`; with dnf present it uses the `tux-dnf` backend.
  Add-on scripts still filter by `package_manager` (`apt`, `dnf` or `any`).
  Managers without an adapter (zypper, nix) open in add-ons-only mode.

See [PORTABLE_LINUX_BUILD.md](PORTABLE_LINUX_BUILD.md) for the rationale and
the verification script (`packaging/check-portable.sh`).

## Triggers

- **Push a tag** `v*` (e.g. `v0.2.1`): builds both containers, then publishes a
  GitHub Release with all files plus `SHA256SUMS`.
- **Manual run** (*Actions → Release → Run workflow*): builds and uploads the
  files as workflow artifacts only.

The version is the tag without the leading `v`; for manual runs it is the
`version` in the root `Cargo.toml`.

## Steps

1. **arch** installs build dependencies with `pacman`, creates an unprivileged
   `builder` (`makepkg` refuses root), runs `makepkg` from `packaging/` and
   verifies that every `libtux_*.so` dlopens cleanly. Its Cargo build uses the
   default features, so the Arch package still has pacman + libalpm support.
2. **ubuntu** installs build dependencies with `apt`, installs stable Rust via
   `rustup`, then runs `packaging/build-portable.sh`. That script compiles with
   `--no-default-features`, assembles the tar.gz and the `.deb` (including
   `DEBIAN/control`), and runs `packaging/check-portable.sh`.
3. **fedora** installs the build toolchain (`cargo`, `rust`, the xcb/x11/wayland
   development packages Slint links against, plus `dnf` and `rpm-build`) and
   runs `packaging/build-rpm.sh`: it compiles the workspace with
   `--profile dist --no-default-features`, packs the source tree into an
   rpmbuild source tarball with the version substituted into
   `packaging/tux-store.spec`, runs `rpmbuild -bb` and collects
   `tux-store-<version>-1.x86_64.rpm` into `dist/`.
4. **release** merges the three artifacts, writes `SHA256SUMS` and publishes.

## Cutting a release

```bash
# bump `version` in Cargo.toml (workspace); pkgver in PKGBUILD is set from the tag
git commit -am "Release 0.2.1"
git tag v0.2.1
git push origin main v0.2.1
```

## Installing the result

```bash
# Arch (full pacman/libalpm support)
sudo pacman -U tux-store-0.2.1-1-x86_64.pkg.tar.zst

# Debian / Ubuntu / any glibc >= 2.35 (apt support, no libalpm)
sudo apt install ./tux-store_0.2.1_amd64.deb

# Fedora / RHEL / CentOS / Rocky / AlmaLinux: run the portable tarball; the
# dnf adapter is built in and uses the system dnf/rpm commands (no librpm link)
tar xzf tux-store-0.2.1-x86_64-linux.tar.gz && ./tux-store-0.2.1/tux-store
```

## Notes

- Arch packages are `.pkg.tar.zst` by default (`PKGEXT` can override this).
- Arch runtime dependencies: `pacman polkit util-linux xdg-utils fontconfig
  libxkbcommon libglvnd`; optional `pacman-contrib` for the Updates tab.
- Portable runtime dependencies: `libc6 (>= 2.35)`, `libgcc-s1`,
  `libfontconfig1`, `curl`, `xdg-utils`, `polkit`, `util-linux`.
- `TUX_BACKEND=pacman` on a non-Arch machine no longer crashes or hangs: the
  override is checked for a real command/database, a notice is logged, and
  automatic detection takes over.
