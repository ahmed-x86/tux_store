# Package / Data Model

Files: `crates/tux-abi/src/message.rs`, `crates/tux-abi/src/text.rs`, `crates/tux-abi/src/package_manager.rs`, `crates/tux-abi/src/paths.rs`

Pure data and pure helpers — no I/O, shared by every module.

`PackageManager` / `PackageManagers` live in
`crates/tux-abi/src/package_manager.rs` and are shared by **every data file**,
not only scripts: values are `pacman`, `apt`, `dnf`, `any`; a field is one string
or a list of 1..=3 managers (`any` stands alone), and a missing field means
`pacman`. All backend trees live under one `data/` folder
(`data/pacman/`, `data/apt/`, `data/dnf/`, plus the shared `data/scripts/`);
`crates/tux-abi/src/paths.rs::for_backend` maps a default-backend path onto
the requesting backend's tree. See [APT_SYSTEM.md](APT_SYSTEM.md).

## Structs

### `Package`
```rust
pub struct Package {
    pub name: String,         // pacman name, e.g. "libreoffice-fresh"
    pub repo: String,         // "extra", "core", … or "aur" when pacman does not know it
    pub version: String,      // repository version, or the local one for foreign packages
    pub description: String,
    pub installed: bool,
    pub installed_version: String, // local version; empty when not installed
    pub update_available: bool,    // backend verdict: version is strictly newer
}
```
`repo = "aur"` is also used for packages that are installed but absent from the sync databases, and as the stub for curated entries pacman cannot find.

`installed_version` and `update_available` are **owned by the backend**, never computed by
the UI. Each engine fills them while it builds a row, comparing the candidate `version`
with the local one using its own package-manager rules: pacman/libalpm use `vercmp`, APT
uses Debian version comparison, DNF uses `rpmvercmp`. Only a **strictly newer** candidate
sets the flag; equal or older versions, a missing local copy, and placeholder candidates
(`unknown`, empty) never do. `Package::set_installed_version` is the shared helper that
records both fields and enforces those guards. The UI copies the flag onto `UiPackage`
and renders the package page's **Update** action from it; it does not read
`UpdatesReady` or compare versions itself. Both fields use `#[serde(default)]`, so older
modules and cached messages still deserialize (flag `false`).

### `Dependency`
`{ name, size_bytes, installed }` — one row of the dependency list.

### `PackageDetails`
The transaction plan as pacman's own resolver reports it.

| Field | Meaning |
|---|---|
| `app_size` | installed size of the package itself |
| `installed_deps` | planned dependencies that are already on disk |
| `new_deps` | planned dependencies that still have to be installed |
| `total_download` | download size of everything not yet installed |
| `total_installed` | installed size of the whole plan |
| `net_upgrade` | installed size of what is **not** already installed (0 when only a reinstall) |
| `dependencies` | installed ones first, then new ones |
| `plan_ok` | `false` when pacman produced no plan (AUR / foreign package) |
| `is_meta` | `true` for a dependency-only package (`base-devel`, `base`, `*-meta`): installed size 0 and a non-empty direct `Depends On`. Both engines use the same rule |
| `members` | direct `Depends On` entries resolved to real packages (first level only): name, repo, version, description, installed flag, installed/download size and `will_install`. Empty for ordinary packages |

`total_footprint()` = `app_size + installed_deps + new_deps`; the UI derives the three bar proportions from it.

### `MetaMember`

`{ name, repo, version, description, installed, installed_size, download_size, will_install }` — one direct dependency of a meta package. `will_install` means the member is missing and is part of the resolved plan. Both `PackageDetails::is_meta` and `members` use `#[serde(default)]`, so old messages / caches without them still deserialize.

### Others
`Addon { label, package }`, `SpecialCase { kind, items, addon_for }`, `Section { id, title, packages }`, `Cover { name, images }`, `UpdateEntry { name, old_version, new_version }`.

`DowngradeEntry { name, repo, local_version, repo_version }` describes one installed package whose local version is newer than its sync repository version. It is produced by `tux_libalpm::downgrades()` and turned into a `UiDowngrade` row by the UI; see [SMART_DOWNGRADES.md](SMART_DOWNGRADES.md).

### `RemoveMode` and `Operation`
```rust
enum RemoveMode { Basic, Reset, Clean, Force, Complete }   // -R -Rn -Rs -Rdd -Rns
enum Operation {
    Install { name },
    Remove { name, mode },
    SystemUpgrade,                 // -Syu
    SystemDowngrade,               // -Syuu
    Downgrade { packages },        // -S <selected packages> only
}
```
A typed `RemoveMode` replaces a raw flag string, so the backend never forwards arbitrary arguments to a privileged command.

`Operation::is_system_change()` is `true` for `SystemUpgrade`, `SystemDowngrade` and `Downgrade { .. }`; it is the shared "this came from the Updates flow" test.

## Helpers (`text.rs`)

- `format_size(bytes)` → `"512 B"`, `"3.42 KiB"`, `"128.00 MiB"`, `"1.20 GiB"`.
- `prettify_name("telegram-desktop")` → `"Telegram Desktop"` (naive per-segment capitalisation; no acronym table).
- `is_valid_package_name(name)` — allow-list: non-empty, ≤ 128 bytes, ASCII alphanumerics and `@ . _ + -`, must not start with `-` or `.`. Used before a name reaches a command line or a cache file name.
- `strip_ansi(text)` — removes `ESC [ … final-byte` sequences.
- `normalize_arabic(text)` — folds Arabic letter variants used by search: `ا/أ/إ/آ/ٱ → ا`, `ي/ى → ي`, `ة/ه → ه`; everything else is unchanged. See [ARABIC_SEARCH.md](ARABIC_SEARCH.md).
- `contains_arabic(text)` — whether the text contains Arabic-script characters, used to enable description matching for Arabic queries.

Sanitising AUR-style suffixes (`-git`, `-bin`, …) lives in `tux-thumbnail/src/names.rs`, because only icon guessing needs it.
