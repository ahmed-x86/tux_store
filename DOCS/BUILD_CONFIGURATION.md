# Build configuration (`build.sh`, Cargo features, verification)

Which package managers a Tux Store build contains is decided **at compile
time**. The backends (`tux-pacman`, `tux-libalpm`, `tux-apt`, `tux-dnf`) are
rlibs that `tux-prime-package-manager` links into the host and into *every*
`libtux_*.so`; there are no per-backend `.so` files. A backend that is not
selected is therefore not compiled and not linked anywhere. Runtime detection
(`detect()`) then chooses among the backends that were compiled in.

## Cargo features (`tux-prime-package-manager`)

| Feature | Compiles | Notes |
|---|---|---|
| `pacman` | `tux-pacman` + `tux-libalpm` (Direct engine only) | |
| `libalpm` | in-process libalpm engine | implies `pacman`; needs `libalpm >= 16` at build time |
| `apt` | `tux-apt` | |
| `dnf` | `tux-dnf` | |
| `addons-only` | nothing | add-on scripts only; the only way to build with no backend |
| `packagekit` | `tux-packagekit` | scaffold, not selectable yet ([ENGINE_FAMILIES.md](ENGINE_FAMILIES.md)); needs `apt` or `dnf` to be useful |
| `second-flatpak`, `second-snap` | `tux-second-package-manager` | scaffolds for secondary package managers |

Bundles: `portable` = `pacman` + `apt` + `dnf` (no C library; what the Fedora
and Ubuntu builds ship), `all` = `portable` + `libalpm` (the Arch build, and
the crate's `default`).

With no backend feature at all the crate fails with a `compile_error!`, so
`cargo build --no-default-features` alone is an error. Plain cargo:

```sh
cargo build --profile dist --workspace --no-default-features \
  --features tux-prime-package-manager/apt,tux-prime-package-manager/dnf \
  --exclude tux-pacman --exclude tux-libalpm
```

The backend crates are workspace members, so `--workspace` would still compile
the unselected ones (unlinked). `build.sh` adds the `--exclude` flags for you.

## `build.sh`

```
./build.sh                         interactive on a terminal, defaults otherwise
./build.sh --yes                   defaults, never ask
./build.sh --with-backends=apt,dnf --dist
./build.sh --enable-apt --disable-libalpm
./build.sh --with-backends=pacman,libalpm
./build.sh --with-second-managers=flatpak,snap
./build.sh --list-backends
./build.sh --dry-run ...           validate, print the plan, build nothing
```

Flag syntax follows the autoconf/ffmpeg convention: `--with-X=LIST` for an
explicit set, `--enable-X` / `--disable-X` for changes to the default set. The
two forms cannot be mixed. Default set: `all` when `pkg-config libalpm >= 16`
succeeds, otherwise `portable`; `TUX_PORTABLE=1` forces `portable`.

Validation (exit status 2, nothing is built): unknown names; an empty backend
set unless `--allow-addons-only`; `libalpm` without libalpm development files
(only a warning under `--dry-run`); `packagekit` without `apt` or `dnf`; no
frontend. `libalpm` without `pacman` adds `pacman` and says so. Before
building, the script prints the backends, secondary managers, frontends, profile, jobs
and the exact cargo command. Other options: `--dev` / `--dist`, `--jobs=N`,
`--cargo-args="..."`, `--no-verify`.

### Frontends

Only the **GUI** exists. The host runs the one module whose
`tux_module_main_loop()` is 1, and only `tux-ui` provides it. The host's own
command-line arguments (`--dump-taxonomy`, `--check-script`, `openpackage`) are
maintenance subcommands, not a CLI. `--cli` and `--tui` are therefore accepted
by `build.sh` and refused with an explanation. A CLI would be a new module
crate talking over the existing message bus; a TUI additionally needs a new
terminal-UI dependency. Both are separate features, not build-flag tweaks.
`--disable-gui` adds `--exclude tux-ui` and is only valid together with
another frontend, i.e. currently never.

## Proving a backend is absent

The pure-Rust backends add no `NEEDED` entry and release builds are stripped,
so `readelf`/`nm` cannot show whether apt or dnf code is inside a binary. Each
backend crate compiles a unique string, `tux-backend-marker:<key>`, into every
binary that links it. `packaging/verify-build.sh --expect=LIST [BIN_DIR]`
greps the host and every `libtux_*.so`:

- an expected backend must appear in at least one artifact (modules that only
  detect the manager do not contain every engine);
- a backend that is not expected must appear in none;
- `libalpm` must not be a `NEEDED` entry unless it is expected.

`build.sh` runs it after a build; `packaging/check-portable.sh` runs it for
the portable build (`EXPECT_BACKENDS` overrides the default `pacman,apt,dnf`).
The host logs the compiled backends, alternative engines and secondary
package managers at start-up (`[host] compiled backends: ...`), which also keeps the registries
reachable from the host binary.

## Not verified in the sandbox this was written in

A libalpm-enabled build (no libalpm development files there), the GUI at
runtime, and the Ubuntu 22.04 glibc baseline. Run `./build.sh --dist` on Arch
and `packaging/check-portable.sh` in the Ubuntu container once.
