# Every pacman usage in the project

> Arabic version: [DOCS_AR/all_pacman_command_used.md](../DOCS_AR/all_pacman_command_used.md).

One audit file that gathers **every place that deals with pacman** in Tux
Store, to be used as a reference before adding a new package manager (apt /
dnf). Its purpose: know which surface needs a different adapter and which surface
can be reused as-is.

> Scope: source code (`crates/`), shipped data (`data/scripts/`), and packaging
> and build (`packaging/`, `.github/`). `target/` and `.git/` are excluded.
> Numbers after `:` are line numbers at the time this report was written.

---

## 1. Quick map

| Surface | File | What it does |
|---|---|---|
| Command runner | `crates/tux-pacman/src/runner.rs:24` | `run_pacman(args)` → `pacman <args>` with `LC_ALL=C`, a timeout, and two pipe readers |
| Output parsers | `crates/tux-pacman/src/info.rs`, `progress.rs` | parse `pacman -Si/-Qi` output and translate pacman's progress phases |
| Queries | `crates/tux-pacman/src/queries.rs` | `-Si`, `-Ss`, `-Sp`, `-Qip`, `-Sl`, `-Qu`, `checkupdates` |
| Taxonomy / repos | `crates/tux-pacman/src/taxonomy.rs` | `pacman-conf`, `-Sl`, `-Sgg`, `-Qg`, plus reads of `pacman.conf` / `mirrorlist` |
| Local database | `crates/tux-pacman/src/localdb.rs` | reads `/var/lib/pacman/local/**/desc` directly instead of `pacman -Q` |
| Progress parsing | `crates/tux-pacman/src/progress.rs` | maps pacman output phases to a 0..1 fraction |
| Install / remove | `crates/tux-libalpm/src/direct.rs:53` | builds `pacman -S / -R… / -Syu / -Syuu / -S / -U` and runs them on a pty |
| libalpm engine | `crates/tux-libalpm/src/libalpm/*` | replaces pacman commands with libalpm calls, but still reads `pacman.conf` |
| Engine gateway | `crates/tux-libalpm/src/lib.rs` | picks `Direct` (pacman) or `Libalpm` from the Engine setting |
| Backend detection | `crates/tux-prime-package-manager/src/lib.rs` | checks `/var/lib/pacman` or `pacman` in `$PATH` |
| Web links | `crates/tux-ui/src/links.rs:22` | reads `/etc/pacman.conf` to build package URLs (archlinux.org / AUR / repo `Server`) |
| Shipped scripts | `data/scripts/*.sh` | 247 of 440 shell scripts call pacman directly; others check `db.lck`, `pacman.conf`, `mirrorlist` |
| Packaging | `packaging/PKGBUILD`, `.github/workflows/release.yml` | depends on pacman and builds releases with it |

---

## 2. Direct commands — `tux-pacman/src/queries.rs`

Every call goes through `runner::run_pacman(&[...], timeout)`. The timeouts come
from constants at the top of the file: `T_INFO=10s`, `T_PLAN=20s`,
`T_SEARCH=8s`, `T_LIST=15s`, `T_CHECK=60s`.

| Line | Command | API | Purpose |
|---:|---|---|---|
| 68 | `pacman -Si -- <names...>` | `packages_by_name` | one batch query for every name on Home / add-on pages; parsed by `parse_info` |
| 103 | `pacman -Qip -- <path>` | `local_package` | metadata of a local `.pkg.tar.*` file (name, version, size) |
| 174 | `pacman -Ss -- <escaped words...>` | `search` | search the sync databases; words are escaped as POSIX regexes |
| 262 | `pacman -Sp --print-format "%n|%s" -- <name>` | `details` | the real install plan (dependencies + download sizes) |
| 276 | `pacman -Si -- <planned...>` | `details` | installed size of every planned package |
| 315 | `pacman -Sl` | `repo_map` | map each package to its repository for installed labels |
| 344 | `pacman -Sl` | `sync_versions` | `name → (repo, version)` map for the downgrade detector |
| 400 | `checkupdates` | `updates` | preferred: syncs a private copy, needs no root, cannot cause a partial upgrade |
| 402 | `pacman -Qu` | `updates` | fallback when `pacman-contrib` is unavailable |
| 330 | `pacman -Sp -- <meta members>` | `details` (meta only) | plan for the missing direct members of an **installed** meta package (one batch) |
| 341 | `pacman -Si -- <meta members>` | `details` (meta only) | member rows (repo, version, size) in one batch |

Both new helpers are `plan_for()` (line 254) and `info_for()` (line 264); they
replace the inline command construction for every details call.

Two more call sites in this file do not add new commands but reuse the ones
above: `installed_packages()` (line 358) combines `localdb::read_all()` with
`repo_map()` → another `-Sl`, and `exact()` goes through `packages_by_name()`.
`runner::in_path("checkupdates")` (line 398) decides between the two update
commands. `info.rs` and `progress.rs` are the parsers for `-Si/-Qi` output and
for pacman's progress phases.

Notes for an apt port:

- `-Si` / `-Ss` ← `apt-cache show` / `apt-cache search`.
- `-Sp` ← `apt-get -s install` or `apt-cache depends` (no exact size equivalent).
- `-Qip` ← `dpkg-deb -I` / `dpkg -I`.
- `-Sl` ← parse `sources.list` + `apt-cache policy`.
- `checkupdates` ← `apt list --upgradable` (after a private `apt update`).

---

## 3. Direct commands — `tux-pacman/src/taxonomy.rs`

Every query here uses `T_QUERY = 20s`.

| Line | Call | Purpose |
|---:|---|---|
| 39 | read `/etc/pacman.d/mirrorlist` | extract official mirror hosts (`mirrorlist_hosts`) |
| 55 | `pacman-conf --repo <repo> Server` | `Server` URLs of one repository (`repo_hosts`) |
| 61 | read `/etc/pacman.conf` | split the file into `[core]`, `[extra]`… sections (`pacman_conf_sections`) |
| 130 | `pacman -Sl` | build `SyncIndex`: all sync packages + installed ones, in `pacman.conf` order |
| 239 | `pacman-conf --repo-list` | repository names in registration order (not sorted A–Z) |
| 282 | `pacman -Sgg` | groups of the sync databases |
| 283 | `pacman -Qg` | groups of locally installed packages (e.g. `cs50`) |

`repo_is_official()` (line 86) decides whether a repo is official by matching
its hosts against `mirrorlist`, or by finding
`Include = /etc/pacman.d/mirrorlist` in its section.

---

## 4. Reading the local database without a pacman process

`crates/tux-pacman/src/localdb.rs`:

- `db_path()` (line 22): `TUX_PACMAN_DBPATH` or `/var/lib/pacman`, then `/local`.
- `installed_names()` (line 35): a single `readdir` yields every installed package.
- `read_all()` / `read_one()` parse `%VERSION%`, `%DESC%`, `%SIZE%`, `%REASON%`
  and (new) `%DEPENDS%` from the `desc` file of each
  `<name>-<version>-<release>` folder. `%DEPENDS%` is what makes an installed
  meta package detectable without spawning pacman.
- A missing `REASON` means "installed explicitly" (`explicit = true`).

Consumers: `queries.rs` (the `installed` flag, details when the plan fails),
`taxonomy.rs` (`SyncIndex.local`), `tux-search/src/lib.rs:27` (refresh the
installed flag in the Home cache), `tux-libalpm/src/direct.rs:29` (downgrade
detector).

apt equivalent: `/var/lib/dpkg/status` (installed packages + state + size) and
`/var/lib/apt/lists/` (sync databases).

---

## 5. Install / remove operations (root privileges)

### 5.1 Building the arguments — `tux-libalpm/src/direct.rs:53`

| `Operation` | Generated arguments |
|---|---|
| `Install { name }` | `pacman -S --noconfirm --color=never -- <name>` |
| `Remove { name, mode }` | `pacman <flag> --noconfirm --color=never -- <name>` |
| `SystemUpgrade` | `pacman -Syu --noconfirm --color=never` |
| `SystemDowngrade` | `pacman -Syuu --noconfirm --color=never` |
| `Downgrade { packages }` | `pacman -S --noconfirm --color=never -- <packages…>` |
| `InstallFile { path }` | `pacman -U --noconfirm --color=never -- <path>` |

Removal modes are defined in `crates/tux-abi/src/message.rs:170`:
`-R` (Basic), `-Rn` (Reset), `-Rs` (Clean), `-Rdd` (Force), `-Rns` (Complete).
`alpm::vercmp` in `direct.rs:28-33` compares local vs sync versions so an
older local package is detected exactly as pacman would detect it.

### 5.2 Execution

- `direct.rs:95` takes the arguments and builds an inner command string with
  `shell_quote`.
- `direct.rs:101`: if the user is root → `script -qec <inner> /dev/null`,
  otherwise → `pkexec script -qec <inner> /dev/null`. Using `script` provides a
  pty so pacman's progress bar streams live.
- `crates/tux-install/src/lib.rs:150` calls `tux_libalpm::run_transaction(..)`
  and turns the events into `OperationOutput/Progress/…` on the bus.
- `crates/tux-install/src/stream.rs:32` splits output on `\n` **and** `\r`
  because pacman redraws its progress bar on the same line.
- `crates/tux-pacman/src/progress.rs` recognises pacman's phases:
  resolving (0–5%), `Retrieving packages` (5–50%), checks (50–70%),
  `(n/m) installing foo` (70–96%), hooks (96%), ceiling 98%.

apt equivalent: `apt-get install -y`, `apt-get remove/purge`,
`apt-get dist-upgrade`, `apt-get install --allow-downgrades`,
`apt install ./file.deb`. There is no direct equivalent of `-Syuu`.

---

## 6. The libalpm engine (no pacman process per query)

`crates/tux-libalpm/src/lib.rs` chooses between:

- `Engine::Direct` → calls `tux_pacman::queries::*` (a pacman command).
- `Engine::Libalpm` → calls `libalpm::*` (the in-process `alpm` library).

Even so, this engine is still tied to the pacman world:

| File | Usage |
|---|---|
| `libalpm/config.rs:38-43` | defaults: `/var/lib/pacman/`, `/var/cache/pacman/pkg/`, `/var/log/pacman.log`, `/etc/pacman.d/gnupg/`, `/usr/share/libalpm/hooks/` |
| `libalpm/config.rs:61` | reads `$TUX_PACMAN_CONF` or `/etc/pacman.conf` (including `Include`, `Server`, architecture, cache/log paths) |
| `libalpm/mod.rs:30-104` | opens `Alpm::new(root, dbpath)`, registers repos and servers from `pacman.conf` |
| `libalpm/mod.rs:110-170` | parses `SigLevel` words, sets sandbox user, log file, GPG dir and hook dirs from the same config |
| `libalpm/mod.rs:178-191` | `answer_question()` mimics `pacman --noconfirm`: picks the first provider, answers "no" to ignores |
| `libalpm/transaction.rs:37-50` | launches `tux-store <helper-flag> JSON` via `pkexec` to run as root |
| `libalpm/query.rs` | search / details / installed / updates / downgrades through `alpm_*` instead of commands |
| `lib.rs:133` | installing a local file **always falls back** to the `pacman -U` pty path |

The whole `libalpm` module is now behind the `libalpm` Cargo feature (default
on for Arch). Portable builds use `--no-default-features`, so none of these
files is compiled and no binary has a `NEEDED` entry for `libalpm.so`. The
Direct engine's `alpm::vercmp` call was replaced by
`tux_pacman::vercmp::vercmp`, a pure-Rust port of pacman's algorithm (epochs,
pkgrel, letters/digits, `~`), so the downgrade detector works in both builds.

---

## 7. Backend and capability detection

- `crates/tux-prime-package-manager/src/lib.rs`: `TUX_BACKEND` wins **only
  when the named manager is really present** (executable or database). An
  absent one produces one non-blocking notice, written to the log, and
  automatic detection takes over: `/var/lib/pacman` and `pacman` in `$PATH`,
  then `apt-get` / `dnf` / … A detected manager without an adapter logs a short
  "detected — only add-on scripts" notice.
- `crates/tux-abi/src/backend.rs:137`: `Capabilities::PACMAN` means every
  feature is available; `ADDONS_ONLY` is used for recognised managers with no
  adapter.
- `crates/tux-script/src/lib.rs:72` and `eval.rs:31`: the script engine re-reads
  files through `load_all_for(backend.kind)` before running / evaluating.

---

## 8. Shipped scripts (`data/scripts/`)

These are not code in `crates/`, but they are **content that really uses
pacman** when an add-on runs, so they are part of the picture for an apt port:

- 440 `*.sh` files in total; **247** contain `pacman`.
- 36 `*.json` files mention pacman, mostly in `"package_manager": "pacman"` or
  in descriptions; there is one real command inside JSON:
  `data/scripts/peazip-id-1.json:9` → `"shell": "pacman -Si peazip … | awk …"`.

Most frequent commands (number of lines they appear on):

| Command | Count | Usage |
|---|---:|---|
| `pacman -Qq …` | 55 | check whether a package exists before install / remove |
| `pacman -U --noconfirm …` | 37 | install a built `.pkg.tar.zst` package |
| `pacman -Rns --noconfirm …` | 25 | remove the package with orphaned dependencies |
| `pacman -Q …` | 19 | read version / state |
| `pacman -Si …` | 18 | compare versions and download size |
| `pacman -S --needed …` | 17+ | install `base-devel`, `curl`, `git`, dependencies… |
| `pacman -Sl multilib` | 2 | check that the multilib repo is enabled |
| `pacman -T …` | 1 | check for unmet dependencies |
| `pacman -Sp --needed --print-format …` | 1 | compute the download size |
| `pacman -Rdd --noconfirm …` | 1 | forced removal in a conflict scenario |

Other pacman files touched by the shipped scripts:

- **27** scripts check `/var/lib/pacman/db.lck` and refuse to run while
  another pacman transaction is in progress (e.g.
  `data/scripts/nvidia-drivers-id-1/checking-your-system.sh:6`).
- `data/scripts/gaming-setup-id-1/checking-your-system.sh:7` checks that
  `[multilib]` is enabled in `/etc/pacman.conf`.
- `data/scripts/fast-mirrors-id-1/` backs up and rewrites
  `/etc/pacman.d/mirrorlist` with `reflector` (4 scripts).
- **7** scripts call `yay`, the AUR helper that wraps pacman.

Install records also carry pacman data: `crates/tux-abi/src/receipt.rs:41`
stores the packages a script installed, and `Script::record.packages` writes
them for the uninstall flow.

All these scripts are now labelled `"package_manager": "pacman"`, except
`hello-test-id-2` and `winrar-wine-id-1` which are `"any"`. Porting them to apt
means writing apt/dpkg copies, or adding a way to pick the command based on the
manager inside the script.

---

## 9. Packaging and build

| File | Usage |
|---|---|
| `packaging/PKGBUILD:9` | `depends=('pacman' 'curl' 'polkit' 'util-linux' …)` |
| `packaging/PKGBUILD:14` | `optdepends=('pacman-contrib: checkupdates…')` |
| `packaging/tux-store.desktop:9` | `Keywords=pacman;packages;software;store;arch;` |
| `.github/workflows/release.yml:33` | `pacman -Syu --noconfirm --needed …` to prepare the release environment |

---

## 10. What does **not** use pacman (important boundaries)

- `crates/tux-ui/*`: never **runs** pacman; it only reads `Backend`/`Capabilities`
  and sends messages on the bus (`tux-ui/src/lib.rs:3`). The one exception is a
  read-only config look-up: `links.rs:22` parses `/etc/pacman.conf` for a repo's
  `Server` URL, and `state.rs:907` labels the Repositories shelf "from pacman.conf".
- `crates/tux-thumbnail/*`: never asks pacman; icons come from files, the icon
  theme and the cache.
- `crates/tux-script/*`: does not run pacman itself; it runs script commands via
  `pkexec script` (`src/runner.rs:140`).
- `crates/tux-taxonomy/*`: uses pacman only for the Categories / Groups
  sections; it has nothing to do with install logic.

---

## 11. Meta packages vs. package groups

Tux Store lists entries such as **Base Devel** (`base-devel`, repo `core`,
version `1-2`) that look like "one package that contains gcc, make, …". Pacman
has two different mechanisms behind entries like this, and the code treats them
differently, so the difference matters for an apt/dnf port.

### 11.1 The difference

| | Meta package | Package group |
|---|---|---|
| A real package? | Yes: it has a name and a version (`1-2`) | No: it is only a tag |
| Shown by `pacman -Q`? | Yes | No |
| Has a version? | Yes | No |
| How it pulls the others | through its own `depends` | through the `groups` field of **each member** |
| Examples | `base`, `base-devel`, `plasma-meta`, `kde-applications-meta` | `gnome`, `gnome-extra`, `xorg`, `plasma`, `kde-applications`, `pro-audio` |

`base-devel` used to be a group and is now a meta package, so older articles
that call it a group describe the older state. As a rough rule, names ending in
`-meta` are usually meta packages.

### 11.2 How pacman knows what is inside

**Meta package.** The package itself is (almost) empty; all it does is declare
dependencies. The list below is simplified; the real one comes from
`pacman -Si base-devel`.

```bash
# simplified PKGBUILD
pkgname=base-devel
pkgver=1
pkgrel=2
pkgdesc='Basic tools to build Arch Linux packages'
arch=('any')
depends=(autoconf automake binutils bison debugedit fakeroot flex gawk gcc
         gettext grep groff gzip libtool m4 make patch pkgconf sed sudo
         texinfo which)
# no package() step that installs files
```

At build time `depends` becomes `depend = gcc` lines in the package's
`.PKGINFO`, and in the sync database (`core.db`) it becomes a `%DEPENDS%`
block in the package's `desc` file. So `pacman -S base-devel` is plain
dependency resolution: there is no special logic for meta packages.

**Package group.** A group has no existence of its own. Each member declares
that it belongs to it:

```bash
# in the PKGBUILD of every member
groups=('gnome')
```

This becomes `group = gnome` in `.PKGINFO` and a `%GROUPS%` block with `gnome`
in the member's `desc` file inside the sync database. `pacman -S gnome` scans
the databases, collects **every package whose `%GROUPS%` contains `gnome`**, and
asks which of them to install (default: all).

### 11.3 How to inspect each kind

```bash
# meta package
pacman -Si base-devel      # "Depends On" from the sync database
pacman -Qi base-devel      # same, if installed
pactree -d1 base-devel     # first level of the tree (pacman-contrib)
pacman -Ql base-devel      # files: usually none / almost none

# group
pacman -Sg                 # every group in the sync databases
pacman -Sg gnome           # members of one group
pacman -Qg gnome           # installed members of one group
pacman -Qg                 # every group among installed packages

# is NAME a package or a group?
pacman -Si NAME            # succeeds  → a package (maybe a meta package)
pacman -Sg NAME            # lists members → a group
```

To list installed packages that own no files (usually meta packages):

```bash
for p in $(pacman -Qq); do
  [ -z "$(pacman -Qlq "$p" 2>/dev/null)" ] && echo "$p"
done
```

### 11.4 Removal behaviour

- **Meta package:** `pacman -R base-devel` removes only the meta package; its
  dependencies stay and become orphans if nothing else needs them.
  `pacman -Rns base-devel` also removes the dependencies that were installed
  as dependencies and are not required by anything else. Anything installed
  explicitly stays. Leftover orphans: `pacman -Qdtq | sudo pacman -Rns -`.
- **Group:** there is no group to delete. `pacman -R <group>` removes every
  installed member of the group.

### 11.5 What this means for Tux Store

- A meta package needs **no special code**. It goes through the same paths as
  any package: `-Si` / `-Sl` (section 2), the install plan from `-Sp` (which
  lists its dependencies), and `Install` / `Remove` (section 5). In the
  Remove modes of section 5.1, **Complete** (`-Rns`) is the one that also
  removes the toolchain behind `base-devel`.
- A group is visible **only** through `pacman -Sgg` and `pacman -Qg`
  (`taxonomy.rs:282-283`, section 3), i.e. in the Groups section. It does not
  appear in `-Si` / `-Sl`. Passing a group name to `Operation::Install` runs
  `pacman -S --noconfirm -- <group>`, which installs the default selection
  (all members).
- Shipped scripts install `base-devel` with `pacman -S --needed` (section 8);
  that relies on the meta-package behaviour above.

Notes for an apt/dnf port:

- Debian-style meta packages are ordinary packages too (for example
  `build-essential`, which depends on `gcc`, `g++`, `make`, `dpkg-dev`,
  `libc6-dev`), so they need nothing special in the apt adapter.
- apt has no package groups; the nearest thing is tasksel tasks, which are
  themselves meta packages. dnf does have groups (`dnf group list`,
  `dnf group info`, `dnf group install`), so a dnf adapter needs its own
  equivalent of `-Sgg` / `-Qg`.

---

## 12. Summary: what needs an apt adapter?

| # | Surface | File | Needed |
|---:|---|---|---|
| 1 | Command runner | `tux-pacman/src/runner.rs` | an `apt`/`dpkg` runner with the same `Captured` interface |
| 2 | Queries | `queries.rs` | `-Si`, `-Ss`, `-Sp`, `-Qip`, `-Sl`, `-Qu` |
| 3 | Taxonomy | `taxonomy.rs` | `pacman-conf`, `-Sgg`, `-Qg`, mirrorlist |
| 4 | Local installed set | `localdb.rs` | `/var/lib/dpkg/status` |
| 5 | Install progress | `progress.rs` | parse `apt-get` output (completely different) |
| 6 | Operations | `tux-libalpm/src/direct.rs` | map `Operation` → apt commands + pty |
| 7 | libalpm engine | `tux-libalpm/src/libalpm/*` | an apt adapter in the `Engine` gateway, or a third engine |
| 8 | Backend detection | `tux-prime-package-manager/src/lib.rs` | add apt as a supported manager instead of `ADDONS_ONLY` |
| 9 | Scripts | `data/scripts/*.sh` | apt/dpkg copies, or per-manager command selection inside scripts |
| 10 | Packaging | `PKGBUILD`, workflow | a `.deb` package / suitable repo + dependencies |
| 11 | UI | `tux-ui/src/state.rs` | almost no change: everything goes through `Backend` + messages |
| 12 | Web links | `tux-ui/src/links.rs:22` | read the new manager's sources (`sources.list.d`) instead of `pacman.conf` |

> Golden rule learned from the current code: everything that knows pacman is
> confined to `tux-pacman` + `tux-libalpm` + `tux-prime-package-manager`. The UI
> and the script engine know nothing about package-manager commands, so adding
> apt is an adapter job in that layer, with no change to the UI.