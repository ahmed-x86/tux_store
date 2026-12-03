# apt → dnf Capability & Command Mapping

> Companion to [APT_SYSTEM.md](APT_SYSTEM.md) and
> [pacman_to_dnf.md](pacman_to_dnf.md). apt is the one other backend Tux Store
> has actually shipped, so this file reuses its design decisions (what became
> a full adapter vs. add-ons-only, what `Capabilities` turns on) as the
> template for dnf, instead of re-deriving everything from pacman.

## Starting point: apt's own `Capabilities::APT`

From APT_SYSTEM.md: search, details, install, remove, updates,
system_upgrade, installed_list, taxonomy_repositories, categories, addons —
**groups and downgrade are off**. dnf should not simply copy that list; it
genuinely supports more.

## Command-for-command

| Concern | apt (`tux-apt`) | dnf equivalent | Same, better, or worse than apt? |
|---|---|---|---|
| Search / info | `apt-cache search` / `apt-cache show` | `dnf search` / `dnf repoquery --info` | same shape |
| Install plan / sizes | `apt-get -s install` (simulate) | `dnf install --assumeno` (transaction summary) | same shape — both are a "simulate" flag you parse, not a clean machine format |
| Install / remove / upgrade | `apt-get` / `dpkg` on a pty, `pkexec`, live progress | `dnf` on a pty, `pkexec`, live progress | identical pattern — reuse `tux-apt`'s pty/elevation code almost verbatim |
| Updates list | `apt-get -s upgrade` | `dnf check-update` | same shape, different exit-code convention (100 vs. apt's text parsing) |
| Installed list | read `/var/lib/dpkg/status` directly (no subprocess) | **no equivalent flat file** — must call `rpm -qa` / `dnf repoquery --installed` | **worse than apt**: apt's biggest shortcut (reading dpkg's status file, like pacman's local db) has no rpm analogue — budget for a subprocess here |
| Repositories | `/etc/apt/sources.list` + `sources.list.d/*.list` | `/etc/yum.repos.d/*.repo` (one file per repo, INI) | same shape, different syntax; still a plain-file parse, no subprocess needed |
| Categories | AppStream (`data_apt/categories.json` + system AppStream) | AppStream — Fedora ships the same `libappstream` / swcatalog data | same, reuse `tux-appstream` for both |
| **Groups** | **off** — "apt has no package groups" | **dnf has comps groups** (`dnf group list`, `dnf groupinstall`) | **better than apt** — dnf should ship `Capabilities.groups = true`; this is a real win, not a feature to drop for "parity" with apt |
| **Downgrades** | **off** — "no installed-vs-Candidate detector yet" | dnf has both the detector (version compare via `dnf repoquery`, same idea as `sync_versions()`) **and** a dedicated `dnf downgrade` subcommand | **better than apt, but conditionally**: `dnf downgrade` only works if an older build is still reachable (local dnf cache or a repo that still carries it, e.g. a vault/archive repo). Ship `Capabilities.downgrade = true`, but have `DowngradeCheckReady` report a per-package "unavailable" reason when no older build can be found, instead of silently doing nothing |
| Meta packages | `Section: metapackages`, or a tiny package (`Installed-Size <= 8 KiB`) with dependencies | no `Section` tag exists; use comps-group membership or a near-zero `%{SIZE}` from `repoquery` | needs its own heuristic (see pacman_to_dnf.md) — do not reuse apt's `Section` check, rpm packages don't carry it |
| Add-on scripts | `package_manager: "apt"` or `"any"` | add `"dnf"` as a third concrete value everywhere `PackageManager` is matched | `tux-abi::package_manager.rs` already allows up to 3 managers per field — just add the variant, no structural change |
| Module loading | `libtux_apt.so`, optional, announces presence only; the real logic lives in the `tux-apt` rlib linked into search/install | same pattern: `libtux_dnf.so` optional + `tux-dnf` rlib linked into `libtux_search.so` / `libtux_install.so` | copy verbatim |
| `TUX_BACKEND` override | honoured only if apt is really present (`apt-get` / `apt` in `$PATH`, or `/var/lib/dpkg/status`) | honoured only if dnf/rpm is really present (`dnf` in `$PATH`, or `/var/lib/rpm`) | same validation shape |
| Detection order | pacman → apt → dnf/zypper/nix (add-ons-only) | insert dnf **before** the add-ons-only fallback, in the same slot apt occupies today: pacman → apt → **dnf (full adapter)** → zypper/nix (still add-ons-only) | this is the one line to change in `tux-backend`'s detection list |

## The honest "worse than apt" list

Be explicit with whoever implements this: dnf is not a strict upgrade over
apt everywhere.

1. No free local-database read (`/var/lib/dpkg/status` / pacman's local dir)
   — every "installed" query is a subprocess.
2. `dnf` / `dnf repoquery` startup is slower than `apt-cache` or pacman's
   direct reads (dnf resolves its full metadata cache on each cold run);
   a persistent daemon mode (`dnf5` + `dnfdaemon`) could help later, but is
   **out of scope** for the first adapter.
3. Progress parsing has no existing pty-output corpus in this repo, unlike
   pacman's well-tested `ProgressTracker` phase table — capture real
   `dnf install` / `dnf remove` transcripts first, then write the phase/band
   table from them, the same way INSTALL_MANAGER.md's table clearly was.

## What this file is for

When `DNF_SYSTEM.md` and the `tux-dnf` crate get written, every row above
should turn into either a line of code or an explicit line in
`DNF_SYSTEM.md`'s own "What does not work yet" section — the same section
apt's own doc keeps honest with "Groups — hidden" and "Downgrades — off".
