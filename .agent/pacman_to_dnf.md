# Pacman → dnf Command Mapping (for the dnf backend)

> Companion to [PACMAN_MANAGER.md](PACMAN_MANAGER.md) and
> [PACKAGE_MODEL.md](PACKAGE_MODEL.md). Written while planning the `tux-dnf`
> adapter, the same way [apt_to_dnf.md](apt_to_dnf.md) compares dnf against the
> already-shipped `tux-apt` adapter. Nothing here is implemented yet — it is
> the lookup table an implementation should follow.

## Why this table exists

pacman is the reference engine: every message, field and capability in Tux
Store was designed around what `pacman -Si` / `-Sp` / `-Ss` / … can answer in
one or two calls. Before dnf gets its own adapter, every pacman call
`tux-pacman` makes has to be matched to a dnf (or rpm) equivalent, so the new
crate answers the same `Message`s with the same shape of data.

## Core command table

| Concern | pacman (`tux-pacman`) | dnf equivalent | Notes |
|---|---|---|---|
| One-shot info for N names | `pacman -Si -- <names>` | `dnf repoquery --info <names>` (or `dnf info <names>`) | `repoquery` is scriptable/stable across dnf4 and dnf5; prefer it over `dnf info` for parsing |
| Resolve install plan (sizes) | `pacman -Sp --print-format "%n\|%s" -- <pkg>` | `dnf install --assumeno --best <pkg>` (parse the "Installing / Installing dependencies" summary table) **or** `dnf repoquery --requires --resolve <pkg>` + `dnf repoquery --qf "%{name}\|%{downloadsize}"` | dnf has no single clean plan-printer like pacman's `--print-format`; the `--assumeno` transaction summary is the closest 1-call analogue — parse its table, not a line-by-line percent stream |
| Search | `pacman -Ss <words>` | `dnf search <words>` or `dnf repoquery --qf … "*<word>*"` | `dnf search` already matches summaries/descriptions, like `-Ss`; keep the same Arabic-folding name/description rule from ARABIC_SEARCH.md |
| Installed packages (explicit only) | read `/var/lib/pacman/local` directly | `rpm -qa --qf '%{NAME}\|%{VERSION}-%{RELEASE}\|...\n'` or `dnf repoquery --installed --userinstalled` | no flat-file shortcut like pacman's local db or dpkg's `status` file exists for rpm; must shell out to `rpm` / `dnf repoquery` |
| "explicit vs dependency" reason | `%REASON%` in `desc` | `dnf repoquery --userinstalled` vs `--installed` | dnf's history/yumdb tracks this the same way pacman's local db does |
| Updates list | `checkupdates` / `pacman -Qu` | `dnf check-update` (exit 100 = updates available, 0 = none, 1 = error) | `dnf check-update` needs no root and does not mutate state, matching the "safe, no partial upgrade" property `checkupdates` gives pacman |
| Sync-repo version (for downgrade detection) | `pacman -Sl` | `dnf repoquery --qf "%{repoid} %{name} %{version}-%{release}"` | first repo wins, same rule as `sync_versions_parse_keeps_first_repository` |
| Version comparison | `alpm_pkg_vercmp` / `tux_pacman::vercmp` (pure-Rust port) | `rpmvercmp` algorithm (epoch:version-release, `~` and `^` modifiers) | **write a pure-Rust `rpmvercmp` port**, mirroring what `tux_pacman::vercmp` already did for pacman, instead of linking `librpm` — keeps the dnf engine dlopen-free like the Direct pacman engine |
| Install | `pacman -S --noconfirm --color=never -- <pkg>` | `dnf install -y -- <pkg>` | same pty + `pkexec` + `script` wrapper as INSTALL_MANAGER.md describes |
| Remove (5 modes) | `-R` `-Rn` `-Rs` `-Rdd` `-Rns` | see the remove-mode table below | dnf's flag set does not line up 1:1; some `RemoveMode`s need composed commands |
| System upgrade | `pacman -Syu` | `dnf upgrade --refresh -y` | `--refresh` forces the metadata sync, matching `-Syu`'s "sync then upgrade" |
| System downgrade (force everything to repo version) | `pacman -Syuu` | `dnf distro-sync -y` | `distro-sync` moves packages to the repository version even if that is older — the accepted dnf analogue |
| Downgrade selected packages | `pacman -S -- <names>` | `dnf downgrade -y -- <names>` | dnf has a **dedicated** downgrade subcommand, but it needs an older build still reachable (local cache or a repo that still carries it) — see apt_to_dnf.md |
| Local package file install | `pacman -U --noconfirm -- <path>` | `dnf install -y -- <path.rpm>` | dnf installs a local `.rpm` the same way it installs a repo name |
| Repo list | `pacman-conf --repo-list` + `/etc/pacman.conf` | `/etc/yum.repos.d/*.repo` (INI sections) or `dnf repolist -v` | `.repo` files are the rpm-world equivalent of pacman.conf sections; `dnf repolist` gives counts without hand-parsing INI |
| Groups | `pacman -Sgg` ∪ `pacman -Qg` | `dnf group list` (comps groups) + `dnf group info <id>` | **dnf actually has groups** (unlike apt) — a capability dnf can turn **on** that apt could not |
| Categories (AppStream) | `libappstream` + `/usr/share/swcatalog/xml/*.xml.gz` | same `libappstream` call; Fedora also ships data under `/usr/share/app-info` | reuse `tux-appstream` unchanged, just extend its search paths if needed |
| Meta / group-only packages | `Installed Size = 0` + non-empty `Depends On` | rpm has no zero-size convention; use a near-zero `%{SIZE}` from `dnf repoquery` **or** comps-group membership as the signal | write a dedicated `is_meta_from_dnf_parts`, do not reuse the pacman heuristic verbatim |

## Remove-mode mapping (dnf has no direct `-Rn` / `-Rdd` equivalents)

| `RemoveMode` | pacman | Suggested dnf command | Caveat |
|---|---|---|---|
| `Basic` | `-R` | `dnf remove -y -- <pkg>` | keeps config by default already (rpm `%config(noreplace)` behaviour) |
| `Reset` | `-Rn` (also drops `.pacsave`) | `dnf remove -y -- <pkg>`, then delete the `%config` files rpm still lists (`rpm -q --configfiles <pkg>` before removal) | rpm does not auto-delete config like pacman's `-n`; enumerate and remove them explicitly |
| `Clean` | `-Rs` (remove now-unneeded deps) | `dnf remove -y -- <pkg>` then `dnf autoremove -y` (or `--setopt=clean_requirements_on_remove=1`) | confirm which option name the installed dnf version honours (dnf4 vs dnf5) |
| `Force` | `-Rdd` (ignore broken deps) | `dnf remove -y --skip-broken -- <pkg>` **or**, as a last resort, `rpm -e --nodeps <pkg>` | dnf has no exact "ignore dependency check" switch; keep the raw-rpm fallback behind a clearly labelled "force" path |
| `Complete` | `-Rns` (program + deps + settings) | `dnf remove -y -- <pkg>` + `autoremove` + the config-file cleanup from `Reset` | compose the two steps above rather than inventing a third code path |

## What ports over unchanged

`is_valid_package_name`, `strip_ansi`, `normalize_arabic` / `contains_arabic`,
the Arabic search-key helper, the pty + `pkexec` + `script` elevation wrapper,
`ProgressTracker`'s phase *bands* (resolve / download / verify / install /
hooks — only the matched strings change, not the state machine), the
one-thread-per-request + generation-counter pattern, and the whole `Message`
bus.

## What must be written new

- `tux-dnf` crate: queries, info-parsing, a progress-string table, `rpmvercmp`.
- `data/dnf/` tree (categories, hidden_packages, group-families, images)
  exactly like `data/apt/`, selected by `paths.rs::for_backend`.
- `Capabilities::DNF` in `tux-abi` — closer to pacman's full set than to
  apt's, because groups and downgrade are both real on dnf.
- A `DNF_SYSTEM.md` doc mirroring `APT_SYSTEM.md`'s structure, including an
  honest "What does not work yet" section.
