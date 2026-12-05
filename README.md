[🇸🇦 العربية](README_AR.md)

# Tux Store

A lightweight, native **software store for Linux**, built specifically for
**Arch Linux**. It is written in **Rust** with a **Slint** interface and wraps
`pacman` in an app-store experience: curated applications, instant search, real
dependency and size details before installing, and a live progress bar that
follows pacman's actual phases.

This is **not just a pacman GUI** — and not only a collection of add-on
scripts. Almost everything you see is driven by files in `data/`:

- `data/pacman/categories.json` — curated Home shelves, in the order you choose.
- `data/pacman/group-families.json` — merges related pacman groups (GNOME, KDE, Xorg…) into one family instead of many rows.
- `data/pacman/hidden_packages.json` — hides packages across Home, search, categories, groups, repositories and (optionally) Installed.
- `data/pacman/special_case_packages/` — add-ons and language packs attached to a parent package (LibreOffice, VLC, Wine, Vim…).
- `data/pacman/addon_categories/` — custom add-on categories with their own titles, icons and keywords, alongside AppStream categories.
- `data/scripts/` — interactive add-on packages: one JSON file describes a guided install / uninstall flow, with variables, checks, choices, progress, screenshots and install records. Every script declares its package manager through `"package_manager"`, and official scripts ship their own helper files and icons here.
- `data/pacman/images/` — bundled icons, per-package icon aliases, remote icon links and the Home cover carousel.
- `data/pacman/screenshots/` — screenshots per package or add-on, from local files, trusted links or Flathub.

Every data JSON declares where it applies with `package_manager` (`pacman` /
`apt` / `dnf` / `any`), or lives in its backend's own subfolder of `data/`
(`data/pacman/`, `data/apt/`, `data/dnf/`: `categories.json`,
`hidden_packages.json`, …); screenshot manifests map one name per backend in
`"packages": {"pacman": …, "apt": …, "dnf": …}`.

Arch (`pacman` / `libalpm`), Debian-family (`apt` / `dpkg`) and Red Hat-family
(`dnf` / `rpm`) are supported. **The `dnf` support is an early beta — incomplete
and not yet stable** (see [DNF_SYSTEM.md](DOCS/DNF_SYSTEM.md) for what works and
what does not). Add-on scripts still filter by `package_manager`.

![platform](https://img.shields.io/badge/platform-Arch%20Linux-1793d1)
![language](https://img.shields.io/badge/language-Rust-dea584)
![ui](https://img.shields.io/badge/UI-Slint-orange)
![release](https://img.shields.io/badge/package-pkg.tar.zst-1793d1)

## Screenshots

<table>
  <tr>
    <td align="center">
      <div>
        <img src="image1.png" alt="Home page" width="100%">
        <div><strong>Home page</strong></div>
      </div>
    </td>
    <td align="center">
      <div>
        <img src="image2.png" alt="Package details" width="100%">
        <div><strong>Package details</strong></div>
      </div>
    </td>
  </tr>
  <tr>
    <td align="center">
      <div>
        <img src="image3.png" alt="A package with language packs" width="100%">
        <div><strong>A package with language packs</strong></div>
      </div>
    </td>
    <td align="center">
      <div>
        <img src="image4.png" alt="Searching for a package" width="100%">
        <div><strong>Searching for a package</strong></div>
      </div>
    </td>
  </tr>
  <tr>
    <td align="center">
      <div>
        <img src="image5.png" alt="Settings" width="100%">
        <div><strong>Settings</strong></div>
      </div>
    </td>
    <td align="center">
      <div>
        <img src="image6.png" alt="Categories" width="100%">
        <div><strong>Categories</strong></div>
      </div>
    </td>
  </tr>
</table>

## How it is built

The build produces a small executable surrounded by shared libraries (`.so`).
The libraries never call one another directly: they talk over a single message
bus.

```
target/release/
├── tux-store              the host executable (no application logic)
├── libtux_ui.so           the Slint interface
├── libtux_search.so       catalog, search, details, installed and update lists
├── libtux_thumbnail.so    icons and cover images
├── libtux_apt.so          optional apt module (apt queries run in libtux_search.so via tux-apt)
├── libtux_dnf.so          optional dnf module (dnf queries run in libtux_search.so via tux-dnf)
└── libtux_install.so      privileged pacman / apt / dnf transactions
```

`tux-search` and `tux-install` never branch on the backend: they call only the
`PackageEngine` trait from `tux-prime-package-manager`, and `tux-backend`
constructs the matching engine once at startup (see
[ENGINE_TRAIT.md](DOCS/ENGINE_TRAIT.md)).

Start at the [main documentation page](DOCS/README.md)
(fully translated into Arabic at [DOCS_AR/README.md](DOCS_AR/README.md)).

## Features

- **An organised Home page** — shelves read from `data/pacman/categories.json`, with a cover carousel at the top.
- **Categories, groups and repositories** — discovered from AppStream and your own `pacman`, with related groups merged into families.
- **Hiding packages** — put names in `hidden_packages.json` to remove them from search, Home, categories, groups, repositories and the Installed tab.
- **Instant search** as you type, with ranked and paginated results.
- **Real size details** — dependencies and sizes come from pacman's own resolver (`pacman -Sp`).
- **A weighted progress bar** that follows download, verification and installation, and never shows 100 % before pacman actually finishes.
- **Installed tab** — the packages you installed explicitly, with a filter.
- **Updates tab** — pending upgrades (via `checkupdates` when available) and an **Update all** button.
- **Five removal modes** — from a basic removal to a full clean-up.
- **Add-ons and language packs** from `data/pacman/special_case_packages/*.json`, plus guided add-on packages that can appear in Categories through `"category"` and declare their package manager with `"package_manager"` (`pacman` / `apt` / `dnf` / `any`); package views are served by the apt adapter on Debian-family systems and by the dnf adapter (beta) on Fedora/RHEL-family systems.
- **Smart icons** — cache first, then bundled icons, then your icon theme, then a single Papirus request, with a failure cache.
- **A Back button** that walks through the packages you opened from suggestions and add-ons.
- **Dark/light theme** saved between runs.

## Requirements

- Linux with `pacman` and `polkit` (for `pkexec`) and `util-linux` (for `script`). The store is aimed at Arch Linux and Arch-based distributions.
- Optional: `pacman-contrib` for safe update checks.
- To build: `rust` and `base-devel`, plus `fontconfig`, `libxkbcommon` and `libglvnd`.

## Installation

**From a release** (Releases page):

```bash
sudo pacman -U tux-store-<version>-1-x86_64.pkg.tar.zst
# or .deb (Debian / Ubuntu):
sudo apt install ./tux-store_<version>_amd64.deb
# or .rpm (Fedora / RHEL family):
sudo dnf install ./tux-store-<version>-1.x86_64.rpm
# or the portable tarball, which runs in place:
tar xzf tux-store-<version>-x86_64-linux.tar.gz
./tux-store-<version>/tux-store
```

**From source:**

```bash
cargo build --release          # builds the executable and all libtux_*.so modules
./target/release/tux-store
```

To install into the system: `sudo make install`, or `cd packaging && makepkg -si`.

> Note: `cargo run` alone is not enough — it builds only the executable, not the modules. Run `cargo build --release` first.

## Usage

```bash
tux-store                          # start the store
tux-store openpackage firefox      # open a package page directly
TUX_LOG=debug tux-store            # detailed log (error|warn|info|debug|trace)
```

| Variable | Purpose |
|---|---|
| `TUX_LOG` | log level |
| `TUX_MODULE_DIR` | where to look for `libtux_*.so` |
| `TUX_DATA_DIR` | location of `categories.json`, icons and covers |
| `TUX_LAZY_STATS` | set to `1` to print lazy-loading counters on exit (optional) |
| `TUX_BACKEND` | force a package-manager backend (`pacman`, `apt`, `dnf`, …) |

Settings and cache: `~/.config/tux-store/` and `~/.cache/tux-store/`.

## Lazy loading

The store only loads what is actually on screen: icons of visible cards, one side-menu section when opened, screenshots of the page you open, and pictures of the cover currently shown. Large lists stay paginated. See the main documentation page for the full details.

## Documentation

Everything starts at the [main documentation page](DOCS/README.md): architecture, the package-engine trait, message bus, the pacman layer, installer, icons, UI, lazy loading, add-ons, releases and contributing — every page is linked from there. The complete Arabic translation starts at the [Arabic main page](DOCS_AR/README.md).

## Contributing

Read the contributing and release sections from the [main documentation page](DOCS/README.md) (in Arabic: [DOCS_AR/README.md](DOCS_AR/README.md)). Releases are built by `.github/workflows/release.yml`.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).
