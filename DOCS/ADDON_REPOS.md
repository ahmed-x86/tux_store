# Add-on repositories

Files: `crates/addon-repos/` (model, loader, grouping),
`crates/tux-prime-package-manager/src/addon_repos_engine.rs` (the layer that adds
them to the side menu), `data/{pacman,apt,dnf}/addon-repos/ahmed-x86/`,
`data/scripts/{crabdisk,nazra}*-id-1.json` (+ folders)

An **add-on repository** is a data-driven group of add-on packages: the add-on
counterpart of a package repository. It is declared by a small JSON file, its
members are the add-on packages that name it, and it appears in the side menu's
**Repositories** section with its own title and picture.

```text
data/pacman/addon-repos/ahmed-x86/
├── ahmed-x86.json
└── ahmed-x86.png          ← the picture shown in the Repositories page
data/apt/addon-repos/ahmed-x86/   ← same file + picture (apt tree)
data/dnf/addon-repos/ahmed-x86/   ← same file + picture (dnf tree)
data/scripts/
├── crabdisk-id-1.json     ← "repo": "ahmed-x86"
├── crabdisk-apt-id-1.json
├── crabdisk-dnf-id-1.json
├── nazra-id-1.json
├── nazra-apt-id-1.json
└── nazra-dnf-id-1.json
```

## One place: `tux-prime-package-manager`

The add-on repositories are added **only** by `tux-prime-package-manager`:
`AddonReposEngine` wraps whichever backend engine was selected and forwards
every call unchanged, except the taxonomy:

- `taxonomy_section(Repository)` returns the add-on repositories first, then
  the backend's own repositories;
- `taxonomy()` does the same for the complete side menu;
- `taxonomy_packages(Repository, "addon-repo:<id>")` is answered by
  `addon-repos` with the repository's add-on packages instead of reaching a
  backend;
- every other id is forwarded to the backend untouched.

No package-manager adapter (`tux-pacman`, `tux-libalpm`, `tux-apt`, `tux-dnf`)
imports `addon-repos` or knows that add-on repositories exist. Adding a new
package manager therefore stays a matter of implementing `PackageEngine` once.
`build_engine` and `build_alternative_engine` both return the wrapped engine, so
the add-on repositories survive an engine switch in Settings.

## Repository JSON

`data/pacman/addon-repos/ahmed-x86/ahmed-x86.json` (the apt and dnf trees hold
the same file):

```json
{
  "schema": 1,
  "id": "ahmed-x86",
  "title": "Ahmed X86",
  "description": "Apps and add-ons published by ahmed-x86 on GitHub, such as CrabDisk and Nazra.",
  "icon": { "file": "ahmed-x86.png" },
  "package_manager": ["pacman", "apt", "dnf"]
}
```

| Key | Required | Meaning |
|---|---|---|
| `schema` | no | `1` (the only version) |
| `id` | yes | the folder name: lowercase letters, digits and `- _ . +` only (max 64) |
| `title` | yes | the row's name in the Repositories page (1–80 characters) |
| `description` | no | one sentence about the repository |
| `icon` | no | where the row's picture comes from, see below |
| `package_manager` | no | which backends it applies to (missing = `pacman`) |

`icon` names **exactly one** source, like an add-on category's icon:

| Key | Thumbnail |
|---|---|
| `file` | a `.svg` / `.png` / `.ico` **next to the JSON** (bare file name) |
| `url` | a plain `https://` link on a trusted host, downloaded once and cached |
| `flathub` | a Flathub **app id** only (`org.gnome.Builder`); the store builds the icon link itself |

The picture is requested under the key `addon-repo-<id>`, so the thumbnail
module caches it like any other picture. Without an `icon` the row shows its
first letter.

## Loading

`addon_repos::load_all_for(kind)` reads:

1. `<backend data root>/addon-repos/` (shipped: `data/pacman/`,
   `data/apt/` or `data/dnf/`, installed under
   `/usr/share/tux-store/<backend>/addon-repos/`);
2. `~/.config/tux-store/addon-repos/` (the user's).

Rules, shared with add-on categories:

- One repository = one folder holding `<folder>.json` (or exactly one `.json`).
- The first repository with a given id wins; a user folder can add one but
  never replace a shipped one.
- A file that fails validation is skipped and logged; the store keeps starting.
- Repositories whose `package_manager` does not support the active backend are
  ignored. `ahmed-x86` lists all three, so it appears on each tree with only
  that backend's add-ons.

## Membership

An add-on joins a repository with one top-level key in its own JSON:

```json
"repo": "ahmed-x86"
```

- One add-on belongs to **at most one** repository; an empty or missing `repo`
  means none.
- The id must be a valid repository id (the same rule as the folder name).
- Nothing is a central package list: the membership lives in each add-on,
  exactly like `category` / `categories`.
- Hidden packages (`hidden_packages.json`) are removed before counts and lists
  are built.

## What the user sees

- In **Repositories**, the add-on repositories are listed first:
  id `addon-repo:ahmed-x86`, title **Ahmed X86**, badge **Add-on repository**,
  subtitle `N packages · M installed`, and the `ahmed-x86.png` picture.
- A declared repository is always listed, even with no add-ons yet (a package
  repository with no packages is still a repository).
- Opening it lists its add-on packages (installed first, then A-Z). Clicking one
  opens the normal add-on page, with Install / Update / Uninstall working as
  usual.
- A repository with no members opens an empty list; add-ons can join it later
  by adding its id to their `repo`.

## The shipped `ahmed-x86` repository

| Add-on id | Backend | App | Asset picked | Installed package |
|---|---|---|---|---|
| `crabdisk-id-1` | pacman | CrabDisk | `crabdisk-<v>-1-x86_64.pkg.tar.zst` | `crabdisk` |
| `crabdisk-apt-id-1` | apt | CrabDisk | `crabdisk_<v>_amd64.deb` | `crabdisk` |
| `crabdisk-dnf-id-1` | dnf | CrabDisk | `crabdisk-<v>-1.x86_64.rpm` | `crabdisk` |
| `nazra-id-1` | pacman | Nazra | `nazra-<v>-1-x86_64.pkg.tar.zst` | `nazra` |
| `nazra-apt-id-1` | apt | Nazra | `nazra_<v>_amd64.deb` | `nazra` |
| `nazra-dnf-id-1` | dnf | Nazra | `nazra-<v>-1.fc45.x86_64.rpm` | `nazra` |

Only the variant of the active backend is listed (`package_manager`), and each
page has a **GitHub releases** link button.

## What a run does

All six scripts share the same step names and the same helper file names; the
constants at the top of each shell file say which app, backend and asset
pattern it serves.

1. **Preflight** (`preflight.sh`) requires `x86_64`, the backend's tools
   (`curl`, `bsdtar`, `pacman`, `pkexec` · `curl`, `dpkg`, `apt-get`, `pkexec` ·
   `curl`, `rpm`, `dnf`, `pkexec`) and GitHub reachability.
2. **Release info** (`release-info.sh`) is one small cache-backed script:
   - `tag` does **one HEAD** on
     `https://github.com/<owner>/<repo>/releases/latest` and reads the
     `Location:` header (no redirect chain, no API, no rate limit);
   - `asset` reads the public `releases/expanded_assets/<tag>` page once and
     picks the first asset matching the backend (`.pkg.tar.zst` + `x86_64|any`,
     `.deb` + `amd64|all`, `.rpm` + `x86_64|noarch`);
   - `size-mb` does one HEAD on the asset for its `Content-Length`.
   Everything is cached in
   `${XDG_CACHE_HOME:-~/.cache}/tux-store/ahmed-x86/<app>-<backend>-release`,
   so the first page open costs a few seconds at most and every later open is
   instant. The tag expires after 5 minutes so new releases show quickly.
   `tag` also fills the page's dynamic `version`, and `size-mb` fills the
   Download size; the installed size comes from the package database once the
   app is installed (`installed-size.sh`).
3. **Download** (`download-package.sh`) fetches the asset with `curl -#` into
   the same cache folder; the `NN%` output moves the progress bar.
4. **Read the real package** (`read-package-name.sh`,
   `read-package-version.sh`):
   - pacman: `.PKGINFO` inside the archive with `bsdtar`;
   - apt: `dpkg-deb -f` (`Package`, `Version`);
   - dnf: `rpm -qp --qf` (`%{NAME}`, `%{VERSION}-%{RELEASE}`).
   Nothing is guessed from the file name or the tag.
5. **Install** after a confirmation dialog showing the package name and
   version, as root through pkexec:
   - pacman: `pacman -U --noconfirm <file>`;
   - apt: `apt-get install -y --no-install-recommends <file>` with
     `DEBIAN_FRONTEND=noninteractive`;
   - dnf: `dnf install -y <file>`.
   The downloaded file is removed afterwards.
6. **Record** the package in the install receipt and finish with
   `"mark": "installed"`.

There is no `update` key, so **Update replays the install flow** with the saved
answers (an idempotent upgrade). The page offers **Update** when the latest tag
is newer than the recorded `installed_version`. **Uninstall** removes only the
recorded packages that are still installed (`pacman -Rns` · `apt-get purge` ·
`dnf remove`).

| Situation | What the user sees |
|---|---|
| not x86_64, missing tool, no internet | **Cannot continue** with the preflight text |
| no release / GitHub unreachable | **Could not read the latest release** |
| release has no package for this backend | **No Arch package found** (same dialog, backend wording) |
| download broken or not a valid package | **The package looks broken** |
| the manager refuses the install | **Installation failed** with its output |

## Adding another repository or app

A new repository is a folder under each backend's `addon-repos/` with `<id>.json`
and its picture; add-ons join it with `"repo": "<id>"`. For another app from the
same publisher, copy one add-on JSON and its folder per backend, change the
repository in `release-info.sh`, the cache file name in `prepare-download.sh`,
the package-reading and removal scripts, and the metadata (`id`, `title`,
`description`, `keywords`, `top_button`).
