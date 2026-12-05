# Every apt usage in the project

> Arabic version: [DOCS_AR/all_apt_command_used.md](../DOCS_AR/all_apt_command_used.md).

One audit file that gathers **every place that deals with apt/dpkg** in Tux
Store. It is the apt counterpart of
[all_pacman_command_used.md](all_pacman_command_used.md): that file is the map
*before* the adapter, this one is the map of what the adapter actually calls and
reads now that it exists.

> Scope: source code (`crates/`), shipped data (`data/`), packaging and build
> (`packaging/`, `.github/`). `target/` and `.git/` are excluded. Line numbers
> are from the time this report was written and can drift.

---

## 1. Quick map

| Surface | File | What it does |
|---|---|---|
| Command runner | `crates/tux-apt/src/runner.rs:29` | `run(program, args, timeout)` → `Captured { stdout, stderr, code, timed_out }` with `LC_ALL=C`, `LANG=C`, `DEBIAN_FRONTEND=noninteractive`, two pipe readers and a hard timeout |
| deb822 parser | `crates/tux-apt/src/info.rs:12` | splits `apt-cache show` / dpkg `status` stanzas, unfolds continuation lines, reads `Installed-Size` (KiB), `Size` (bytes), `Depends`, and the meta rule |
| Queries | `crates/tux-apt/src/queries.rs` | `apt-cache show --no-all-versions`, `apt-cache search`, `apt-get -s install` (Inst-line parser), `apt-get -s upgrade`, `dpkg-deb --field` |
| Local database | `crates/tux-apt/src/localdb.rs:52` | reads `/var/lib/dpkg/status` and `/var/lib/apt/extended_states` directly — no process spawned |
| Taxonomy / repos | `crates/tux-apt/src/taxonomy.rs:41` | reads `/etc/apt/sources.list` and `/etc/apt/sources.list.d/*.list` / `*.sources`; Groups stay empty |
| Progress parsing | `crates/tux-apt/src/progress.rs:54` | maps apt/dpkg transcript lines to a monotonic 0..1 fraction, capped at 98 % |
| Version comparison | `crates/tux-apt/src/vercmp.rs:6` | Debian `epoch:upstream-revision` comparison, `~` sorts before everything |
| Transactions | `crates/tux-apt/src/transaction.rs:76` | maps `Operation` → apt/dpkg commands and runs them through `pkexec script -qec` on a pty |
| Capabilities | `crates/tux-abi/src/backend.rs:155` | `Capabilities::APT` — what apt can and cannot do |
| Dispatch | `crates/tux-search/src/lib.rs`, `crates/tux-install/src/lib.rs:157` | on `BackendKind::Apt`, answer through `tux_apt::*` instead of `tux_libalpm::*` |
| Optional module | `crates/tux-apt-module/src/lib.rs:26` | cdylib `libtux_apt.so`, exports the bus module `"apt"` |
| Data metadata | `data/pacman/*.json`, `data/pacman/special_case_packages/`, `data/pacman/screenshots/` | `package_manager` fields and the `data/apt/` subfolder of `data/` |
| Packaging | `packaging/build-portable.sh:33`, `:50` | ships every `libtux_*.so`, including the optional `libtux_apt.so`, in the tarball and the `.deb` |

---

## 2. The two new crates

- **`crates/tux-apt`** — `[lib] crate-type = ["rlib"]`, linked into `tux-search`
  and `tux-install`. Public modules: `runner`, `info` (deb822 parser), `localdb`
  (dpkg status reader), `queries`, `taxonomy`, `progress`, `vercmp` and
  `transaction`. It is a plain library (no bus, no FFI) so it can be unit-tested
  like `tux-pacman`.
- **`crates/tux-apt-module`** — `[lib] crate-type = ["cdylib"]`, produces the
  optional `libtux_apt.so`. It uses `tux_abi::export_module!(AptModule, "apt")`
  and only announces on the bus that the apt adapter is installed (it logs on
  `Message::UiReady`). All real work happens in the `tux-apt` rlib linked into
  `tux-search` / `tux-install`. The host already treats every `libtux_*.so` as
  optional, so a pacman-only install simply omits this file and works as before.

No apt adapter code lives in `tux-ui` or in the script engine.

---

## 3. Direct commands — `tux-apt/src/queries.rs`

Every call goes through `runner::run(..)` with the same budgets as tux-pacman:
`T_INFO=10s`, `T_PLAN=20s`, `T_SEARCH=8s`, `T_LIST=15s`, `T_CHECK=60s`.
`apt` itself is never parsed (its CLI is not stable); only `apt-cache`,
`apt-get`, `dpkg-deb` and direct file reads are used.

| Line | Command | API | Purpose |
|---:|---|---|---|
| 29 | `apt-cache show --no-all-versions <names...>` | `packages_by_name` | one batched query for all names on Home / add-on pages; deb822 stanzas; unknown names become an `aur` stub (the pacman behaviour is preserved) |
| 83 | `apt-cache search <words...>` | `search` | names come from `name - short description` lines; details come from one batched `apt-cache show`; normalised-name ranking, Arabic description matching, cap 200 — the same rules as pacman search |
| 128 | `apt-get -s install <targets...>` | `plan_for` | the real install plan without root; `-s` (simulate) |
| 112 | parse `Inst <pkg> [oldver] (<newver> <repo> [<arch>])` | `plan_names` | the planned package set; the summary lines (`Need to get`, `After this operation`) are totals only and are not parsed |
| 142 | `apt-cache show --no-all-versions <planned...>` | `show_many` | one batch gives `Installed-Size` (KiB) and `Size` (download bytes) for every planned package — the same two-step shape as pacman's `-Sp` + `-Si` |
| 157 | plan + show, or member plan for a meta package | `details` | fills `app_size`, `installed_deps`, `new_deps`, `total_download`, `total_installed`, `net_upgrade`, `dependencies`, `is_meta`, `members` and `plan_ok` |
| 239 | direct dpkg status read | `installed_packages` | explicitly installed packages only (auto-installed dependencies filtered out) |
| 255 | `apt-get -s upgrade` | `updates` | `Inst` lines become `UpdateEntry { name, old_version, new_version }` |
| 282 | — | `downgrades` | intentionally empty for now (see section 11) |
| 292 | `dpkg-deb --field <path> Package Version Installed-Size` | `local_package` | metadata of an absolute, existing local `.deb` file (`.pkg.tar.*` on pacman) |

The plan flags and the real install flags must stay identical (especially
Recommends, which apt installs by default). The `Inst` parser is deliberately
narrow: it only extracts names from simulation output.

---

## 4. Local database reads — no apt/dpkg process

- `/var/lib/dpkg/status` (`localdb::status_path`): deb822 stanzas; a package
  counts as installed only when `Status: install ok installed` (entries such as
  `deinstall ok config-files` or `half-installed` are skipped). Fields used:
  `Package`, `Version`, `Installed-Size` (KiB → bytes), `Description`,
  `Section`, `Depends`, `Architecture`.
- `/var/lib/apt/extended_states` (`localdb::auto_set`): `Auto-Installed: 1`
  marks a package installed as a dependency — the apt equivalent of pacman's
  `%REASON%`. A missing entry means "installed explicitly".
- Multiarch: the same name can appear for several architectures; `map_all()`
  keys by name, with the native architecture winning.
- `info::parse_stanzas()` handles blank-line separated stanzas and unfolds
  continuation lines (a space or tab at the start of a line) into one value.

Consumers: `queries.rs` (installed flag, details fallback, installed list),
`search` (refresh of the installed flag), and `taxonomy.rs` (installed count
shown on repository rows). This keeps the "read the database directly, spawn
nothing" property of pacman's `localdb.rs`.

---

## 5. Capabilities and backend detection

`crates/tux-abi/src/backend.rs:155` defines `Capabilities::APT`:

| Feature | apt |
|---|---|
| `search`, `details`, `install`, `remove` | yes |
| `updates`, `system_upgrade` | yes |
| `installed_list` | yes |
| `taxonomy_repositories`, `categories` | yes |
| `addons` | yes |
| `taxonomy_groups` | **no** — apt has no package groups |
| `downgrade` | **no** yet — needs explicit `pkg=version` targets |

`Backend::new(BackendKind::Apt)` selects this set, so apt is a real backend and
no longer shows the "only add-on scripts" notice. `crates/tux-backend/src/lib.rs`
keeps `TUX_BACKEND` as the first choice and verifies the manager is present
(`apt-get` / `apt` in `$PATH`, or `/var/lib/dpkg/status`); otherwise a notice is
shown and automatic detection takes over. Automatic detection still prefers
pacman, then apt, then dnf / zypper / nix. The UI only reads `Backend` /
`Capabilities` and never runs an apt command.

---

## 6. Data metadata and per-backend variants

- `crates/tux-abi/src/package_manager.rs` is now **shared by every data file**,
  not only scripts: `PackageManager` is `pacman`, `apt`, `dnf` or `any`, and
  `PackageManagers` accepts one string or a list of 1..=3 values (`any` must
  stand alone). A missing field still means `pacman`, so old files keep working.
- `crates/tux-abi/src/paths.rs` (`for_backend`) redirects apt lookups
  `data/`'s own `apt/` subfolder; the shared `data/scripts/` and the pacman
  tree under `data/pacman/` stay as they were. Shipped examples:
  `data/apt/categories.json`, `data/apt/hidden_packages.json`,
  `data/apt/group-families.json`, `data/apt/images/remote_images.json` and
  `data/apt/images/icons/custom_icons.json`.
- Screenshot manifests carry a backend map, e.g.
  `"packages": {"pacman": null, "apt": "kdenlive"}` in the apt tree; names are
  approximate Debian/Ubuntu package names, not null placeholders.
- Add-on categories (`data/pacman/addon_categories/`) and special-case packages
  (`data/pacman/special_case_packages/`) carry `package_manager`, so they only appear
  for the matching backend. Scripts use the same field through
  `load_all_for(backend.kind)`.

Curated Home names are still Debian names in the apt variants; a name that apt
cannot resolve becomes an `aur`-labelled stub instead of breaking the shelf.

---

## 7. Privileged transactions — `tux-apt/src/transaction.rs`

`command_for()` maps each `Operation` to an argv. Common prefix:
`env LC_ALL=C DEBIAN_FRONTEND=noninteractive APT_LISTCHANGES_FRONTEND=none NEEDRESTART_MODE=a`
— set **inside** the inner command because `pkexec` resets the environment.
Config-file conflicts are handled with
`-o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold`.

| `Operation` | Command |
|---|---|
| `Install { name }` | `apt-get -y -o …force-confdef -o …force-confold install -- <name>` |
| `Remove { name, mode }` | see below |
| `SystemUpgrade` | `sh -c "apt-get -y -o … update && apt-get -y dist-upgrade"` |
| `SystemDowngrade` | `apt-get -y --allow-downgrades install` (no entries yet) |
| `Downgrade { packages }` | `apt-get -y --allow-downgrades install <packages…>` (explicit versions intended) |
| `InstallFile { path }` | `apt-get -y install <path>` (absolute `.deb`, so dependencies resolve) |

Remove modes (`crates/tux-abi/src/message.rs`):

| Mode | Command |
|---|---|
| Basic | `apt-get -y remove -- <name>` |
| Reset | `apt-get -y purge -- <name>` |
| Clean | `apt-get -y remove --auto-remove -- <name>` |
| Force | `dpkg --remove --force-depends -- <name>` |
| Complete | `apt-get -y purge --auto-remove -- <name>` |

Execution follows the pacman pipeline: root → `script -qec <inner> /dev/null`,
otherwise `pkexec script -qec <inner> /dev/null`; every argument is
`shell_quote`d and `script` provides the pty so output streams live. `pump()`
uses `tux_abi::stream::{Utf8Stream, LineSplitter}` — so `\n` **and** `\r` split
lines — strips ANSI escapes in the progress tracker, and emits
`TxEvent::Output` / `TxEvent::Progress` to `tux-install`, which forwards them as
`Message::OperationOutput` / `OperationProgress`. Only a real exit code 0 makes
the UI reach 100 %.

---

## 8. apt progress phases — `tux-apt/src/progress.rs`

Install / upgrade milestones: `Reading package lists` (1 %), `Building
dependency tree` (2 %), `Reading state information` (3 %), "additional/new
packages will be installed" (5–6 %), `Need to get` (45 %), `Selecting previously
unselected package` (55 %), `Preparing to unpack` (60 %), `Unpacking` (65 %),
`Setting up` (80 %), `Processing triggers for` (96 %). `Get:` / `Hit:` lines
advance the download band 5→50 %, `Fetched` sets 50 %, and `Setting up` lines
advance 70→96 %. Removal has its own table (`Removing` → 65 %).

The tracker is monotonic, never emits above the 98 % ceiling, and only rises —
the same contract as pacman's progress parser.

---

## 9. Meta rule and package groups

`info::is_meta()` is the single rule, with **no hard-coded name list**:

```
Section == "metapackages"
OR (Installed-Size <= 8 KiB AND Depends is non-empty)
```

`depends_names()` takes the first alternative of each comma-separated
dependency, drops version constraints and architecture qualifiers, and is used
for meta members and for installed-package detection. For an installed meta
package whose own plan is empty, `details()` resolves the plan from its direct
members and shows them as `MetaMember` rows — the same UI as pacman.

apt has no package groups (tasksel tasks are themselves meta packages), so
`taxonomy_groups = false` and `tux-apt::taxonomy` only lists repositories from
`sources.list` / `sources.list.d`.

---

## 10. Tests and fixtures

`cargo test` covers the adapter inside `crates/tux-apt`:

| File | Tests |
|---|---|
| `info.rs` | `deb822_fixture`, `meta_detection` — stanza unfolding, KiB/byte sizes, `Depends` grammar, both branches of the meta rule |
| `localdb.rs` | `parses_status` — installed vs `deinstall ok config-files`, version, size, depends |
| `queries.rs` | `parses_inst_lines` — the `Inst` parser on a simulated `-s install` transcript |
| `taxonomy.rs` | `parses_one_line_sources` — a `deb http://archive.ubuntu.com/ubuntu jammy main` line |
| `progress.rs` | `monotonic_and_capped` — a full `Get:` / `Fetched` / `Unpacking` / `Setting up` / triggers transcript |
| `vercmp.rs` | `debian_rules` — epochs, `~`, revisions, `+b1`, leading zeros |

The `info.rs` module comment records the provenance: **all fixtures come from
real `apt-cache show` / dpkg `status` output on Ubuntu 22.04** (for example the
`curl 7.81.0-1ubuntu1.30` stanza and the `bash 5.1-6ubuntu1.1` status entry).

---

## 11. What is NOT done yet

These are the remaining milestones from `.agent/pacman_to_apt.md`:

- **dnf adapter** — dnf / zypper / nix still run with `Capabilities::ADDONS_ONLY`.
- **apt downgrade** — `Capabilities::APT.downgrade = false` and
  `queries::downgrades()` returns an empty list. The transaction command shape
  (`--allow-downgrades` with explicit versions) exists, but there is no
  installed-vs-Candidate detector (`apt-cache policy`) feeding it.
- **apt groups** — no Groups section on apt; `taxonomy_groups = false`.
- **apt script variants** — `data/scripts/` is still labelled `pacman` (or
  `any`); only `any` scripts appear on apt. Per-script apt copies are not
  included yet.
- **apt receipt paths** — install receipts still record package names as
  before; apt-specific recording/verification for the uninstall flow is not
  done yet.

Also outstanding from the original plan: a full Debian/Ubuntu container matrix,
a libapt in-process engine (apt deliberately stays on the Direct engine), and
web links derived from `sources.list` rather than `pacman.conf`.

---

## 12. Summary

| Surface | pacman | apt |
|---|---|---|
| Runner | `tux-pacman::runner::run_pacman` | `tux-apt::runner::run` (same `Captured`) |
| Info | `-Si` key/value | deb822 stanzas (`info.rs`) |
| Installed set | `/var/lib/pacman/local/**/desc` | `/var/lib/dpkg/status` + `extended_states` |
| Plan | `pacman -Sp` | `apt-get -s install` + `Inst` parser + `apt-cache show` |
| Updates | `checkupdates` / `-Qu` | `apt-get -s upgrade` |
| Repos | `pacman.conf` + `-Sl` | `sources.list(.d)` |
| Upgrade / remove | `pacman -Syu / -R…` on a pty | `apt-get / dpkg` via `pkexec script -qec` |
| Progress | pacman phases | apt/dpkg phases, same 98 % contract |

> Golden rule, unchanged: everything that knows a package manager is confined
> to the adapter layer (`tux-pacman`/`tux-libalpm`/`tux-backend` for Arch,
> `tux-apt` + `tux-apt-module` for apt, plus the thin `tux-search` /
> `tux-install` dispatch). The UI and the script engine know nothing about
> package-manager commands.
