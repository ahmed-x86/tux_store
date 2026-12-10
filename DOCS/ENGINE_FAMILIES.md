# Engine families, alternative engines and secondary package managers

Two different questions are kept apart on purpose.

## 1. Alternative engines for the same ecosystem (families)

A **family** is the package *format* an engine manages: `arch` (pacman
packages), `deb`, `rpm` (`tux_abi::package_engine::family`). Engines of one
family are interchangeable ways to do the same job: on Arch, Direct pacman and
libalpm; on Debian/Ubuntu, `tux-apt` and (planned) PackageKit; on Fedora,
`tux-dnf` and PackageKit.

- `EngineOption` carries a `family`. `BackendKind` stays the key of the `data/`
  trees and catalogs; an engine reports the ecosystem it serves through
  `PackageEngine::kind()`, so PackageKit on Debian reports `Apt` and the apt
  categories, scripts and hidden lists keep working with no new data tree.
- `tux-prime-package-manager::family_engine_options(kind, own_options)` returns
  the engine's own options plus the compiled-in alternatives of the same family
  that are *selectable* and whose tool is present. `switcher_visible(options)`
  is true only when some family has two or more members, so a machine with one
  choice shows no switcher. The grouping step is the pure function
  `group_options`, unit-tested.
- Selection is by id: `Message::EngineChanged{engine_id}` →
  `PackageEngine::set_engine_by_id`. Saved ids are unchanged (`direct`,
  `libalpm`), so existing `config.json` files keep working.

### PackageKit (scaffold)

`crates/tux-packagekit`, feature `packagekit`. It follows the recipe in
[ENGINE_TRAIT.md](ENGINE_TRAIT.md) but implements nothing yet: availability is
`pkcon` in `PATH`, queries are empty, `Capabilities::NONE`. The registry marks
it `selectable: false`, so Settings never offers it. Planned transport: the
`pkcon` command line (no C library); a D-Bus client is the alternative if
`pkcon` output is too coarse. **Not wired:** switching a running module from
`tux-apt` to another crate's engine. Today a module owns one engine object and
the switch happens *inside* it (Direct ↔ libalpm); swapping the object itself
(an `RwLock<Arc<dyn PackageEngine>>` in `tux-search`/`tux-install`/`tux-ui`) is
the work that remains before PackageKit can be made selectable.

## 2. Secondary package managers (Flatpak, Snap)

Secondary package managers **augment** the primary manager instead of
replacing it, so they are a separate category: the trait
`tux_abi::second_package_manager::SecondPackageManager`, the crate
`tux-second-package-manager` (one Cargo feature and one folder per manager)
and `second_package_manager_registry()` / `second_package_manager_infos()`.
They never appear in `available_engines()`, and `Capabilities` gets no bit for
them (it describes the single primary engine).

Reasons for a separate trait: no distro taxonomy, user-level installs for
Flatpak vs root for Snap, native ids that are not distro package names and can
collide with them, several managers active at once. Package ids are composite:
`second_package_id("flatpak", "org.mozilla.firefox")` →
`flatpak:org.mozilla.firefox`. Their results reuse `Package` (the existing
`repo` field names the remote).

The scaffold reports availability only (`flatpak` / `snap` in `PATH`); queries
and transactions are the trait defaults ("unsupported"). Settings already has a
"Second package manager settings" section (shown only when at least one manager
is compiled in) with one list page and an empty settings page per manager.
**Not done:** enabling/disabling managers in `config.json`, and the bus plumbing
(a defaulted `source` on search/details/install requests) that would merge their
results into search. Flatpak/Flathub is also shipped as a standalone add-on
script that installs Flatpak itself; the secondary manager is about browsing and
installing *through* an installed Flatpak, so the two do not clash.
