---
name: tux-store-apt-adapter
description: Use when adding or porting apt/dpkg support (Debian, Ubuntu, Mint, Pop!_OS) to Tux Store, or whenever a pacman command, pacman file path, pacman output parser or pacman-only script must get an apt equivalent. Covers the full inventory of where Tux Store touches pacman (crates tux-pacman, tux-libalpm, tux-backend, tux-ui links, data/scripts, packaging, CI), the pacman-to-apt command mapping, parsers, progress phases, taxonomy, meta packages, scripts, packaging, tests and a milestone order. Also use for TUX_BACKEND=apt, Capabilities/ADDONS_ONLY, "Debian support", "apt backend", "replace pacman calls".
---

# Tux Store: adding the apt adapter

Source of truth for this skill: the project's audit file `DOCS/all_pacman_command_used.md` (Arabic copy: `DOCS_AR/all_pacman_command_used.md`), plus `PACMAN_MANAGER.md`, `INSTALL_MANAGER.md`, `PACKAGE_MODEL.md`, `SMART_DOWNGRADES.md`, `TAXONOMY.md`, `ARCHITECTURE.md`, `RELEASING.md`. Line numbers below are from the audit at the time it was written and **drift**: re-grep (`grep -rn "pacman" crates/ data/scripts packaging .github`) before editing.

The apt column is design guidance written without a Debian machine at hand. **Every apt output format and flag below must be verified on a real Debian/Ubuntu (a container is fine), and the real output saved as a test fixture, before a parser is written against it.**

## Implemented so far

The adapter now exists, so treat the implemented parts below as the current
state and the rest of this skill as the plan / reference:

- **`crates/tux-apt`** (rlib): `runner`, `info` (deb822 parser), `localdb`
  (dpkg status + extended_states), `queries`, `taxonomy`, `progress`, `vercmp`
  and `transaction`, linked into `tux-search` / `tux-install`, which dispatch to
  it on `BackendKind::Apt`. Its unit-test fixtures came from real Ubuntu 22.04
  outputs.
- **`Capabilities::APT`** in `tux-abi::backend`: search, details, install,
  remove, updates, system_upgrade, installed_list, taxonomy_repositories,
  categories and addons; **not** groups, **not** downgrade yet.
- **Dispatch** in `tux-search` (queries, search, details, updates, list) and
  `tux-install` (`tux_apt::transaction::run_transaction`) instead of touching
  shared pacman code paths.
- **Data metadata**: `PackageManagers` (`pacman`/`apt`/`dnf`/`any`) is shared
  from `tux-abi`, every data JSON carries `package_manager` or lives in a
  per-backend subfolder of `data/` (`data/pacman/`, `data/apt/`), and
  screenshot manifests have
  `"packages": {"pacman": …, "apt": …}`.
- **Optional `libtux_apt.so`** from `crates/tux-apt-module` (cdylib exporting
  the bus module `"apt"`); it is optional at load time like every `libtux_*.so`.
- **Docs**: `DOCS/all_apt_command_used.md` / `DOCS_AR/all_apt_command_used.md`
  plus `APT_SYSTEM.md` (EN/AR) and short apt notes in the related EN/AR pages.

Still open: a dnf adapter, apt downgrade, apt groups, apt script variants and
apt receipt paths (see section 13 for the original milestone order).

## 0. Workflow

1. Re-run the greps, compare with section 2, and note anything new since the audit.
2. Follow the milestone order in section 13. Each milestone must compile, pass `cargo test --workspace`, and leave pacman behaviour untouched.
3. For each apt command: run it in a container, save stdout/stderr as a fixture under the crate's tests, then write the parser.
4. Never run destructive apt commands on the host while developing. Use `apt-get -s` (simulate) or a container.
5. At the end update the docs (section 14).

## 1. Architecture rules that must not be broken

- **Golden rule:** everything that knows a package manager lives in `tux-pacman` + `tux-libalpm` + `tux-backend` (plus the thin `tux-search` / `tux-install` adapters). The UI and the script engine know nothing about package-manager commands. An apt port is an adapter job in that layer with essentially no UI change.
- `tux-ui` never **runs** pacman/apt. It reads `Backend` / `Capabilities` and sends bus messages. Only read-only config look-ups are allowed there (`links.rs:22`).
- Modules talk through `tux_abi::message::Message` (JSON over a C ABI). New fields need `#[serde(default)]` so old messages still deserialize. Every ABI entry point is wrapped in `catch_unwind` (`panic = "unwind"` must stay).
- `tux-search`, `tux-install`, `tux-thumbnail` check the active backend first and answer `Message::Unsupported { backend, feature }` for anything not supported.
- One transaction at a time (`busy` flag in `tux-install`); the flag is cleared before `OperationFinished` is published.
- Names reaching a command line pass `is_valid_package_name` (`tux-abi/src/text.rs`): non-empty, <= 128 bytes, ASCII alphanumerics and `@ . _ + -`, must not start with `-` or `.`. **This allow-list rejects `:`**, which apt needs for architecture qualifiers (`libc6:i386`) and for versions with epochs (`1:2.3-4`). Add a separate validator for versions and for `name:arch`, keep the same paranoia (no shell metacharacters, no leading `-`), and always pass targets after `--` when the tool accepts it (verify; `pkg=version` arguments are positional).
- Recommended crate layout (design choice, confirm with the owner): a new `tux-apt` crate that mirrors the public surface of `tux-pacman` (`runner`, `info`/deb822 parser, `localdb` -> dpkg status reader, `queries`, `taxonomy`, `progress`), and dispatch on `Backend.kind` in `tux-search`, `tux-install`, `tux-libalpm`'s gateway (or a renamed gateway crate). Do not sprinkle `if apt` through pacman code.

## 2. Inventory of pacman surfaces and their apt replacement

### 2.1 Quick map

| Surface | File | What it does today | apt replacement |
|---|---|---|---|
| Command runner | `tux-pacman/src/runner.rs:24` | `run_pacman(args)` -> `pacman <args>` with `LC_ALL=C`, timeout, two pipe-reader threads, adaptive polling, kill on timeout | same `Captured { stdout, stderr, code, timed_out }` interface; `run("apt-cache" / "apt-get" / "dpkg-query" / "dpkg-deb", ..)` (the generic `run(program, args, timeout)` already exists) |
| Output parsers | `info.rs`, `progress.rs` | parse `-Si/-Qi` key/value output; map progress phases | deb822 stanza parser; apt-get progress parser (section 5.4) |
| Queries | `queries.rs` | `-Si -Ss -Sp -Qip -Sl -Qu checkupdates` | section 3 |
| Taxonomy / repos | `taxonomy.rs` | `pacman-conf`, `-Sl`, `-Sgg`, `-Qg`, reads `pacman.conf` / `mirrorlist` | section 7 |
| Local database | `localdb.rs` | reads `/var/lib/pacman/local/**/desc` directly | `/var/lib/dpkg/status` + `/var/lib/apt/extended_states` (section 3.2) |
| Install / remove | `tux-libalpm/src/direct.rs:53` | builds `pacman -S/-R../-Syu/-Syuu/-U` and runs on a pty | section 5 |
| libalpm engine | `tux-libalpm/src/libalpm/*` | libalpm calls instead of commands, still reads `pacman.conf` | none at first (section 6) |
| Engine gateway | `tux-libalpm/src/lib.rs` | picks `Direct` or `Libalpm` | add apt dispatch |
| Backend detection | `tux-backend/src/lib.rs:14` | `TUX_BACKEND` wins, else `/var/lib/pacman`, `pacman`, `apt-get`, `dnf`, `zypper`, `nix` in that order | add `Capabilities::APT` instead of `ADDONS_ONLY` (section 8) |
| Web links | `tux-ui/src/links.rs:22` | reads `/etc/pacman.conf` to build package URLs (archlinux.org / AUR / repo `Server`) | section 10 |
| Shipped scripts | `data/scripts/*.sh` | 247 of 440 call pacman | section 9 |
| Packaging | `packaging/PKGBUILD`, `.github/workflows/release.yml` | depends on pacman, releases built in an Arch container | section 11 |

### 2.2 `tux-pacman/src/queries.rs` (all calls go through `runner::run_pacman(&[...], timeout)`)

Timeouts: `T_INFO=10s`, `T_PLAN=20s`, `T_SEARCH=8s`, `T_LIST=15s`, `T_CHECK=60s`. Keep the same budgets for apt.

| Line | pacman command | API | Purpose |
|---:|---|---|---|
| 68 | `pacman -Si -- <names...>` | `packages_by_name` | one batch query for every name on Home / add-on pages; parsed by `parse_info`; unknown names become an `aur` stub (or local data when installed) |
| 103 | `pacman -Qip -- <path>` | `local_package` | metadata of a local `.pkg.tar.*` file |
| 174 | `pacman -Ss -- <escaped words...>` | `search` | search sync DBs; words escaped as POSIX regex |
| 262 | `pacman -Sp --print-format "%n\|%s" -- <name>` | `details` | the real install plan (dependencies + download sizes) |
| 276 | `pacman -Si -- <planned...>` | `details` | installed size of every planned package |
| 315 | `pacman -Sl` | `repo_map` | package -> repository, for installed labels |
| 344 | `pacman -Sl` | `sync_versions` | `name -> (repo, version)`, first repository wins; feeds downgrade detection |
| 400 | `checkupdates` | `updates` | preferred: private sync copy, no root, no partial upgrade; exit code 2 = no updates |
| 402 | `pacman -Qu` | `updates` | fallback without `pacman-contrib`; exit 1 = none |
| 330 | `pacman -Sp -- <meta members>` | `details` (meta only) | plan for the missing direct members of an installed meta package, one batch |
| 341 | `pacman -Si -- <meta members>` | `details` (meta only) | member rows (repo, version, size), one batch |

Helpers: `plan_for()` (line 254) and `info_for()` (line 264) replace inline command construction for every details call. `installed_packages()` (358) combines `localdb::read_all()` with `repo_map()` (another `-Sl`). `exact()` goes through `packages_by_name()`. `runner::in_path("checkupdates")` (398) picks the update command. Details flow: plan (names + download sizes) -> one `-Si` for installed sizes -> `app_size`, `installed_deps`, `new_deps`, `total_download`, `total_installed`, `net_upgrade`; an empty plan means a foreign/AUR package and `plan_ok = false`. Search: normalised-name match (Arabic folding, lower-case, ignoring space `-` `_` `.`), Arabic queries also match descriptions, results de-duplicated and ranked (exact, prefix, shorter first), cap 200, `installed` flag from the local DB. Keep all of that: only the data source changes.

### 2.3 `tux-pacman/src/taxonomy.rs` (`T_QUERY = 20s`)

| Line | Call | Purpose |
|---:|---|---|
| 39 | read `/etc/pacman.d/mirrorlist` | official mirror hosts |
| 55 | `pacman-conf --repo <repo> Server` | `Server` URLs of one repo |
| 61 | read `/etc/pacman.conf` | split into `[core]`, `[extra]`... sections |
| 130 | `pacman -Sl` | `SyncIndex`: all sync packages + installed, in `pacman.conf` order |
| 239 | `pacman-conf --repo-list` | repo names in registration order (never sorted A-Z) |
| 282 | `pacman -Sgg` | groups of sync DBs |
| 283 | `pacman -Qg` | groups of installed packages (e.g. `cs50`) |

`repo_is_official()` (86): official if the repo's hosts match `mirrorlist`, or its section has `Include = /etc/pacman.d/mirrorlist`.

### 2.4 `tux-pacman/src/localdb.rs`

`db_path()` (22): `TUX_PACMAN_DBPATH` or `/var/lib/pacman` + `/local`. `installed_names()` (35): one `readdir`. `read_all()` / `read_one()` parse `%VERSION% %DESC% %SIZE% %REASON%` and `%DEPENDS%` (needed to detect an installed meta package without spawning pacman) from each `<name>-<version>-<release>/desc`. Missing `REASON` = installed explicitly. Consumers: `queries.rs`, `taxonomy.rs` (`SyncIndex.local`), `tux-search/src/lib.rs:27`, `tux-libalpm/src/direct.rs:29` (downgrade detector).

### 2.5 `tux-libalpm` and install

| File | Usage |
|---|---|
| `direct.rs:53` | builds the argument lists (table in 5.1) |
| `direct.rs:28-33` | `alpm::vercmp(local, sync)` for the downgrade detector |
| `direct.rs:95`, `:101` | `shell_quote` inner command; root -> `script -qec <inner> /dev/null`, else `pkexec script -qec <inner> /dev/null` |
| `tux-install/src/lib.rs:150` | calls `tux_libalpm::run_transaction(..)`, turns events into `OperationOutput/Progress/Finished` |
| `tux-install/src/stream.rs:32` | splits output on `\n` and `\r` |
| `tux-pacman/src/progress.rs` | pacman phase parser |
| `libalpm/config.rs:38-43, :61` | defaults `/var/lib/pacman/`, `/var/cache/pacman/pkg/`, `/var/log/pacman.log`, `/etc/pacman.d/gnupg/`, `/usr/share/libalpm/hooks/`; reads `$TUX_PACMAN_CONF` or `/etc/pacman.conf` |
| `libalpm/mod.rs:30-104, :110-170, :178-191` | `Alpm::new`, repos/servers, `SigLevel`, sandbox user, log, GPG, hooks; `answer_question()` mimics `--noconfirm` |
| `libalpm/transaction.rs:37-50` | root helper via `pkexec tux-store <helper-flag> JSON` |
| `libalpm/query.rs` | search/details/installed/updates/downgrades through `alpm_*` |
| `lib.rs:133` | installing a local file always falls back to the direct `pacman -U` path |

### 2.6 Other

`crates/tux-script/src/lib.rs:72`, `eval.rs:31`: script engine re-reads files through `load_all_for(backend.kind)`. `crates/tux-abi/src/backend.rs:137`: `Capabilities::PACMAN` = everything, `ADDONS_ONLY` for recognised managers without adapter. `crates/tux-abi/src/receipt.rs:41`: install receipts store the packages a script installed (`Script::record.packages`) for the uninstall flow. `crates/tux-script/src/runner.rs:140`: script commands run via `pkexec script`. `tux-thumbnail` and `tux-ui` never ask pacman. `tux-taxonomy` uses pacman only for Categories/Groups.

## 3. Queries: pacman -> apt

Always: `LC_ALL=C`, never parse `apt` (its CLI is not stable and prints a warning); use `apt-cache`, `apt-get`, `dpkg-query`, `dpkg-deb`, `dpkg`.

### 3.1 Per-command mapping

| pacman | apt equivalent | Notes |
|---|---|---|
| `-Si -- names` | `apt-cache show --no-all-versions <names>` | deb822 stanzas separated by blank lines, continuation lines start with a space. Fields: `Package`, `Version`, `Architecture`, `Installed-Size` (**KiB**), `Size` (download **bytes**), `Depends`, `Section`, `Description`, `Filename`. Unknown name: non-zero exit and `E: No packages found`/`Unable to locate`; keep the "unknown name -> stub" behaviour. |
| `-Ss -- words` | search from an in-memory index | `apt-cache search` returns only `name - short description`, no repo/version. Prefer building an index from the lists (3.3) once per refresh and reusing the existing normalisation/ranking. |
| `-Sp --print-format` (plan) | `apt-get -s install <pkg>` | `-s` needs no root. Parse `Inst <pkg> [oldver] (<newver> <repo> [<arch>])` lines for the set, then one `apt-cache show` for `Size`/`Installed-Size` per planned package (same two-step shape as pacman). The summary lines (`Need to get`, `After this operation`) are totals only. **Use exactly the same flags in the plan and in the real install** (e.g. whether Recommends are installed; apt installs them by default, pacman has no such concept). |
| `-Qip file` | `dpkg-deb --field file.deb Package Version Installed-Size` (or `dpkg-deb -I`) | `.deb` instead of `.pkg.tar.*` |
| `-Sl` | read `/var/lib/apt/lists/*_Packages*` | repo is encoded in the file name (`<host>_<path>_dists_<suite>_<component>_binary-<arch>_Packages`); files may be compressed (`.lz4`, `.xz`, `.gz`) depending on configuration, so verify; fallbacks: `apt-cache dumpavail`, `apt-cache policy`. Needed by `repo_map`, `sync_versions`, `SyncIndex`, search. |
| `checkupdates` | `apt list --upgradable` after a private refresh | A private no-root refresh needs separate state/cache dirs (`-o Dir::State=... -o Dir::Cache=...` with a copy of `status`); verify it works unprivileged. First milestone may use the last real refresh only (like the `-Qu` fallback) and say so in the UI. |
| `-Qu` | `apt-get -s upgrade` / `apt list --upgradable` | beware "kept back" and Ubuntu phased updates |
| `-T deps` | `apt-get check` | |

### 3.2 Local database (`localdb.rs` -> dpkg)

- `/var/lib/dpkg/status`: stanzas. Installed only when `Status: install ok installed` (exclude `deinstall ok config-files`, `half-installed`, ...). Fields: `Package`, `Version`, `Installed-Size` (KiB), `Description`, `Depends`, `Architecture`.
- Reason (pacman `%REASON%`): `/var/lib/apt/extended_states` has `Auto-Installed: 1` per automatically installed package; absent = explicit.
- Multiarch: the same name can appear for several architectures. Key by `name` (native arch) and decide how to show foreign-arch copies.
- Keep the "read the file directly, spawn nothing" property.

### 3.3 Repository index

One shared in-memory index (name -> repo, version, description, sizes, depends) built from `/var/lib/apt/lists`, invalidated after `OperationFinished`, `ScriptEnded`, `EngineChanged` (same triggers as the taxonomy cache). `-Sl` first-repository-wins becomes "highest apt priority wins": prefer `apt-cache policy <pkg>` Candidate for correctness when a pin or PPA is involved.

### 3.4 Version comparison and downgrade detection

`alpm::vercmp` is replaced by Debian version comparison (epoch, upstream, revision, `~` sorts before everything). Use a vetted implementation (e.g. a `debversion`-style crate) or `dpkg --compare-versions a gt b`; test with epochs and tildes. The pacman rule is "local newer than the sync repo" (`vercmp == Greater`). On apt the same situation appears after removing a PPA/backports; compare **installed vs Candidate** from `apt-cache policy`. Packages not in any repo are ignored (as today). `DowngradeEntry { name, repo, local_version, repo_version }` stays unchanged.

## 4. Meta packages and groups on apt

The feature already exists for pacman (details page badge, member list, `is_meta`/`members` fields, `plan_for`/`info_for`, `%DEPENDS%` in `localdb.rs`). Rules that carry over: **no hard-coded name list**; detection comes from package data, so it works for any repository and for locally installed foreign packages.

- **Detection does not transfer as-is.** On Arch the signal is "installed size 0 + non-empty Depends". Debian packages normally ship `/usr/share/doc/<pkg>/` (copyright), so `Installed-Size` is small but not 0. Candidate signals, to be evaluated on real data (`build-essential`, `ubuntu-desktop`, `task-gnome-desktop`, `default-jdk`, `linux-image-generic`, plus ordinary packages as false-positive checks): `Section: metapackages`; installed package owning no files outside `/usr/share/doc` (`dpkg -L`); repo package with tiny `Installed-Size` and non-empty `Depends`; transitional dummy packages (`Section: oldlibs`, description "transitional dummy package"). Combine signals; document the final rule and its known misses.
- **Members** = first-level `Depends` only (not Recommends/Suggests, although apt installs Recommends by default; show them separately or not at all, and say which). Parse the Depends grammar: alternatives `a | b` (show the first resolvable alternative or both), version constraints `(>= 1.2)`, architecture qualifiers `:any`, `:i386`, and **virtual packages** (resolve via Provides / `apt-cache policy` / the same resolver the plan uses).
- Removal: `apt-get remove meta` leaves members; `apt-get purge --auto-remove meta` removes members that were auto-installed and are no longer needed. Keep the UI note next to Remove.
- Debian-style meta packages are ordinary packages for install/remove/plan; no special transaction code.
- **Groups:** apt has no package groups (nearest: tasksel tasks, which are meta packages; dnf has real groups). Default for apt: hide the Groups section through the capabilities set (section 8). Optional later: use the Debian `Section:` field as a browse axis, as a deliberate design decision, not a silent substitute.

## 5. Install / remove / upgrade operations

### 5.1 Argument table (`direct.rs:53`)

| `Operation` | pacman today | apt |
|---|---|---|
| `Install { name }` | `pacman -S --noconfirm --color=never -- <name>` | `apt-get install -y -- <name>` (+ flags in 5.2) |
| `Remove { name, mode }` | `pacman <flag> --noconfirm --color=never -- <name>` | see 5.3 |
| `SystemUpgrade` | `pacman -Syu ...` | `apt-get update` then `apt-get -y dist-upgrade` (run both in one elevated `sh -c`, or two sequential steps sharing one progress run); decide `upgrade` vs `dist-upgrade`/`full-upgrade` with the owner (`dist-upgrade` handles changed dependencies and may remove packages) |
| `SystemDowngrade` | `pacman -Syuu ...` | **no equivalent.** Emulate: `apt-get install -y --allow-downgrades <pkg>=<repo_version> ...` for every `DowngradeEntry` |
| `Downgrade { packages }` | `pacman -S ... -- <packages>` | same command with only the selected entries, **explicit versions** (`DowngradeEntry.repo_version`), `--allow-downgrades` |
| `InstallFile { path }` | `pacman -U ... -- <path>` | `apt-get install -y ./file.deb` (absolute path, so dependencies resolve; `dpkg -i` does not) |

Keep the existing safety: non-empty `Downgrade` list, every name validated, `InstallFile` re-validated (absolute, existing regular file, suffix `.deb`, no control characters), always through the direct pipeline.

### 5.2 Elevation, environment and non-interactive flags

Same pattern as pacman: root -> `script -qec "<inner>" /dev/null`, otherwise `pkexec script -qec "<inner>" /dev/null`, all arguments shell-quoted. `pkexec` resets the environment, so set variables **inside** the inner command (`env LC_ALL=C DEBIAN_FRONTEND=noninteractive ...`). Things to set/verify so nothing blocks on a prompt (the app cannot answer):

- `DEBIAN_FRONTEND=noninteractive`, `APT_LISTCHANGES_FRONTEND=none`, `NEEDRESTART_MODE=a` (Ubuntu's needrestart prompts otherwise).
- `-o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold` for config-file conflicts.
- Disable colour and the fancy progress bar (`-o Apt::Color=0`, `-o Dpkg::Progress-Fancy=0`, verify names); `strip_ansi` currently removes only `ESC [ ... final-byte` and apt's fancy bar uses other escapes.
- `script` provides the pty so output streams live (same reason as pacman). Its stdin pipe stays open.

### 5.3 Remove modes (`message.rs:170`)

| Mode | pacman | apt |
|---|---|---|
| Basic | `-R` | `apt-get remove -y` |
| Reset | `-Rn` | `apt-get purge -y` (also deletes config files) |
| Clean | `-Rs` | `apt-get remove -y --auto-remove` |
| Force | `-Rdd` | `dpkg --remove --force-depends <pkg>` (needs root; skips dependency checks) |
| Complete | `-Rns` | `apt-get purge -y --auto-remove` |

### 5.4 Progress parsing (`progress.rs` equivalent)

Contract to keep: **monotonic**, **capped at 98 %** (only a real exit code 0 produces 1.0), floors only rise, `\n` and `\r` both split lines, escapes stripped first, a known package is matched by the longest name prefix. pacman bands today: resolve 0-5, download 5-50, checks 50-70, install 70-96, hooks 96. Proposed apt bands (verify against recorded transcripts):

| Phase | Band | Signals |
|---|---|---|
| resolve | 0-5 % | `Reading package lists`, `Building dependency tree`, `Reading state information`, `The following NEW packages will be installed` |
| download | 5-50 % | `Get:n http://... [size]` lines (count n/N, or weighted by sizes from the plan), `Fetched ...` |
| unpack | 50-75 % | `Selecting previously unselected package`, `Preparing to unpack`, `Unpacking <pkg> (<ver>)` |
| configure | 75-96 % | `Setting up <pkg> (<ver>)` |
| triggers | 96 % | `Processing triggers for ...` |

Removal: `Removing <pkg> (<ver>)` lines. `apt-get update` (system upgrade) has its own `Hit:`/`Get:`/`Ign:` lines. An alternative is apt's machine-readable status stream (`-o APT::Status-Fd=<n>`, lines `dlstatus:` / `pmstatus:`); it needs an extra fd through `pkexec` + `script`, so evaluate it only if text parsing proves fragile.

### 5.5 Locks and the busy flag

pacman: `/var/lib/pacman/db.lck`. apt/dpkg: `/var/lib/dpkg/lock-frontend`, `/var/lib/dpkg/lock`, `/var/lib/apt/lists/lock`, `/var/cache/apt/archives/lock`. Scripts that currently refuse to run while `db.lck` exists need the dpkg equivalent (or a shared helper); the store's `busy` flag still serialises its own operations.

## 6. libalpm engine on apt

Phase 1: **direct engine only** (commands through the pty), engine setting forced to Direct for apt. A libapt-based in-process engine (e.g. evaluating the `rust-apt` crate) is a later, separate decision; it would also need its own root helper like `libalpm/transaction.rs`. Never leave an apt user on `Engine::Libalpm` (it reads `pacman.conf` and opens `/var/lib/pacman`).

## 7. Taxonomy on apt

- **Repositories:** sources from `/etc/apt/sources.list`, `/etc/apt/sources.list.d/*.list` (one-line) and `*.sources` (deb822: `Types`, `URIs`, `Suites`, `Components`, `Signed-By`). Row = origin/suite/component (design choice; pacman rows are `[section]`s). Keep "registration order, never sorted A-Z". Official vs Third-party: compare with the distro's default hosts from `/etc/os-release` (`ID`, `ID_LIKE`) or the `Origin:` of the Release file; keep an "unknown" fallback. Package count and installed count come from the repository index joined with the dpkg status.
- **Groups:** hide (section 4) unless a deliberate mapping is added.
- **Categories:** AppStream already works on Debian-family systems; confirm `tux-appstream` covers `/usr/share/swcatalog/xml`, `/var/lib/swcatalog`, `/var/cache/swcatalog` and legacy `/usr/share/app-info`, `/var/lib/app-info`. Component `pkgname` joins the repository index exactly like `pacman -Sl` does today.
- Hidden packages (`hidden_packages.json`) apply unchanged.

## 8. Backend detection and capabilities

- `tux-backend`: keep `TUX_BACKEND` override first; the detection order already contains `apt-get`. Add `Capabilities::APT` next to `Capabilities::PACMAN` in `tux-abi/src/backend.rs`, listing exactly which `Feature`s apt supports (search, details, install, remove, updates, installed, downgrade, install-file; taxonomy repositories + categories; **not** groups until mapped).
- Keep `ADDONS_ONLY` for managers without an adapter (dnf, zypper, nix).
- With apt supported, Home should use the curated shelves (`categories.json` package names are **pacman names**: apt names differ, e.g. `firefox` vs `firefox-esr`, `libreoffice-fresh` vs `libreoffice`). Provide a per-backend name map (e.g. a `names.apt` override in `data/`) instead of rewriting the shared file, and keep unknown names as stubs.

## 9. Shipped scripts (`data/scripts/`)

247 of 440 `*.sh` files contain `pacman`; 36 `*.json` mention it (usually `"package_manager": "pacman"`; one real command inside JSON: `peazip-id-1.json:9`). All scripts are labelled `"package_manager": "pacman"` except `hello-test-id-2` and `winrar-wine-id-1` (`"any"`). The `package_manager` field decides which scripts appear per backend (`SCRIPTS_SYSTEM.md#package-managers`). **Do not mass-convert.** Add apt variants per script (sibling files or a per-manager selector inside the script), label them, start with a small high-value set, and leave AUR-dependent scripts pacman-only.

| Count | pacman usage | apt equivalent |
|---:|---|---|
| 55 | `pacman -Qq pkg` (exists?) | `dpkg-query -W -f='${Status}' pkg` contains `install ok installed` |
| 37 | `pacman -U --noconfirm file` | `apt-get install -y ./file.deb` |
| 25 | `pacman -Rns --noconfirm` | `apt-get purge -y --auto-remove` |
| 19 | `pacman -Q pkg` (version/state) | `dpkg-query -W -f='${Version}\n' pkg` |
| 18 | `pacman -Si` (versions, sizes) | `apt-cache show` / `apt-cache policy` |
| 17+ | `pacman -S --needed` (e.g. `base-devel`, `curl`, `git`) | `apt-get install -y` (already skips installed; `build-essential` for `base-devel`) |
| 2 | `pacman -Sl multilib` | no `multilib` repo; 32-bit is multiarch: `dpkg --print-foreign-architectures`, `dpkg --add-architecture i386` |
| 1 | `pacman -T` | `apt-get check` |
| 1 | `pacman -Sp --needed --print-format` (download size) | `apt-get -s install` + `apt-cache show` `Size` |
| 1 | `pacman -Rdd --noconfirm` | `dpkg --remove --force-depends` |
| 27 | `db.lck` check | dpkg/apt lock files (5.5) |
| 4 | `fast-mirrors-id-1` rewrites `/etc/pacman.d/mirrorlist` with `reflector` | no direct equivalent (distro mirror selection differs); leave pacman-only |
| 1 | `gaming-setup-id-1` checks `[multilib]` in `pacman.conf` | multiarch check as above |
| 7 | `yay` (AUR helper) | no apt equivalent; stay pacman-only |

Install receipts (`receipt.rs:41`) store package names, so the uninstall flow works with apt names without structural change; verify the recorded names are the apt names for apt installs.

## 10. Web links (`tux-ui/src/links.rs:22`)

Today: parses `/etc/pacman.conf` for the repo `Server` URL and builds archlinux.org / AUR / mirror links. For apt derive the distro from `/etc/os-release`: Debian -> `https://packages.debian.org/<pkg>`, Ubuntu -> `https://packages.ubuntu.com/<pkg>`; other derivatives follow `ID_LIKE`; third-party repositories get no package page (or their `URIs` base). `state.rs:907` labels the Repositories shelf "from pacman.conf": make the label backend-aware.

## 11. Packaging, build and CI

- Today: `packaging/PKGBUILD:9` `depends=('pacman' 'curl' 'polkit' 'util-linux' ...)`, `:14` `optdepends=('pacman-contrib: checkupdates...')`, `tux-store.desktop:9` `Keywords=pacman;packages;software;store;arch;`, `.github/workflows/release.yml:33` `pacman -Syu --noconfirm --needed ...` inside an `archlinux:latest` container producing a tarball, a `.pkg.tar.zst` and `SHA256SUMS`.
- apt: a `.deb` (e.g. with `cargo-deb` or `dpkg-buildpackage`) whose dependencies provide `pkexec`/polkit, `script(1)`, `xdg-utils`, fontconfig, libxkbcommon, libGL. **Package names differ per release** (the polkit/pkexec package was split in newer Debian; `script` ships in `bsdutils` or `util-linux` depending on release): verify per target.
- Add a Debian/Ubuntu build job to the workflow, keep the Arch job, and keep the portable tarball (runs in place). Add `debian` keywords to the `.desktop` file.
- The binary itself must not assume pacman exists at runtime.

## 12. Tests and verification

- Fixtures from real outputs: `apt-cache show` (several packages incl. a meta package), `apt-get -s install` (new, already installed, with Recommends), dpkg `status`, `extended_states`, a full install transcript with `Get:`/`Unpacking`/`Setting up`/`Processing triggers`, a removal transcript, an `apt-get update` transcript.
- Unit tests: deb822 parser, status/extended_states reader, `Inst` line parser, Depends grammar (alternatives, constraints, `:any`, virtual), Debian version comparison (epochs, `~`), progress tracker (monotonic, cap 98 %, longest-name match), name/version validators, meta-package detector (positives and false positives).
- Container matrix: current Debian stable and the latest Ubuntu LTS at least. Run the real install/remove only inside containers or VMs.
- Regression: after every milestone `cargo build`, `cargo clippy`, `cargo test --workspace` on pacman unchanged. Manual smoke test on Arch must show no visual or behavioural change.
- Test the unsupported paths (`TUX_BACKEND=dnf`) still return `Unsupported` and show add-ons only.

## 13. Milestones (each shippable)

1. **M0 spike:** collect fixtures, decide crate layout, `Capabilities::APT` skeleton, nothing user-visible.
2. **M1 read-only:** backend detection, dpkg status reader, `-Si`/search/details/plan, repository index, Home shelves with the apt name map.
3. **M2 transactions:** install/remove/modes, non-interactive environment, progress parser, locks, `InstallFile`.
4. **M3 updates:** updates list, system upgrade, downgrade detection and the three downgrade operations.
5. **M4 taxonomy:** repositories, categories, Groups hidden by capability, links and labels.
6. **M5 meta packages:** apt detection rule + member list (reuse the existing UI).
7. **M6 scripts:** apt-labelled variants for the chosen set.
8. **M7 packaging and docs:** `.deb`, CI job, documentation.

## 14. Documentation to update when done

Mirror the audit for apt as `DOCS/all_apt_command_used.md` and `DOCS_AR/all_apt_command_used.md`; update `all_pacman_command_used.md` (EN and AR) section 12 table, `PACMAN_MANAGER.md` (backend layer, queries), `INSTALL_MANAGER.md` (elevation, flags, progress bands), `PACKAGE_MODEL.md` (any new fields), `TAXONOMY.md` (apt repositories, Groups hidden), `SCRIPTS_SYSTEM.md` (`package_manager` values), `RELEASING.md` (Debian job, `.deb`).

## 15. Pitfalls checklist

- `is_valid_package_name` rejects `:`; versions contain `:` `~` `+`.
- Multiarch duplicates in `status` and in the lists.
- Recommends are installed by default; plan and install must use identical flags.
- Config-file prompts, needrestart prompts and listchanges can block a non-interactive run.
- apt's fancy progress bar uses escapes that `strip_ansi` does not strip.
- `apt` (not `apt-get`) is unstable for parsing.
- Pins, holds, PPAs and phased updates change what "the repo version" is: use `apt-cache policy` Candidate.
- `-Syuu` has no equivalent; downgrades need explicit `pkg=version`.
- Curated package names in `categories.json` are Arch names.
- Do not leave an apt user on the libalpm engine.
- Do not rewrite shared pacman code paths to support apt; add an adapter and dispatch.
