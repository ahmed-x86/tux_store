# Flatpak support in Tux Store

This document is the implementation blueprint for native Flatpak support in
Tux Store. Flatpak is a **secondary package manager**: it runs next to the
system's primary package engine (pacman, apt, or dnf), never replaces it, and
never appears in the primary engine selector.

The integration is a pure-Rust adapter around the `flatpak` command-line tool,
Flatpak's AppStream catalogs, and Flatpak's read-only metadata files. Tux Store
does not link `libflatpak`, OSTree, GLib, GIO, or GObject, and does not modify
Flatpak installations directly: every state-changing action goes through the
`flatpak` executable. The base build must keep working with no Flatpak code
compiled in and with no `flatpak` binary installed.

Status: **design / not implemented yet**. The repository currently contains
only the secondary-manager scaffold:

- `crates/tux-second-package-manager` with the `flatpak` Cargo feature and
  `FlatpakManager`, which reports whether `flatpak` is in `PATH`.
- `tux-abi::second_package_manager::SecondPackageManager` and composite ids
  such as `flatpak:org.mozilla.firefox`.
- `tux-prime-package-manager` registry helpers and the `second-flatpak` build
  feature.
- Settings → **Second package manager settings** → **Flatpak** with the
  **Set up Flatpak** entry that opens the shipped setup add-on
  (`data/scripts/flatpak-setup-*`).

Everything below describes what to build on top of that scaffold.

## 1. Goals and non-goals

### Goals

- Browse cached Flatpak AppStream catalogs and installed Flatpaks.
- Search Flatpaks from system and user installations and show full details:
  description, developer, categories, icons, screenshots, releases, links,
  remote origin, installed scopes, permissions, add-ons, and end-of-life
  notices.
- Install, remove, update, upgrade, repair, and clean up Flatpak apps and
  runtimes through `flatpak`.
- Add and remove remotes, and install local `.flatpakref` files and `.flatpak`
  bundles.
- Show live operation output and progress, support cancellation, and report
  errors in plain language.
- Keep Flatpak optional at compile time and at runtime. No Flatpak process is
  started during startup, and no Flatpak library becomes a dependency.
- Keep the UI responsive: every query and transaction runs off the bus thread.

### Non-goals

- Replacing or wrapping the primary package manager.
- Implementing Flatpak's downloader, OSTree storage, or sandbox runtime.
- Managing Snap through this design (Snap keeps the existing scaffold).
- Adding a CLI or TUI frontend; Tux Store currently has only the Slint GUI.
- Automatically refreshing catalogs or contacting remotes at startup.
- Silently deleting application data or silently accepting a remote's trust
  settings.

## 2. Architecture

```text
Slint UI (tux-ui)
   │  source-aware Flatpak requests
   ▼
Message bus (tux-abi::message)
   ├── tux-search  ── catalog, search, details, installed, updates, remotes
   └── tux-install ── install/remove/update/upgrade/repair/cleanup transactions
          │
          ▼
tux-second-package-manager::FlatpakManager   (trait adapter)
          │
          ▼
tux-flatpak (new pure-Rust rlib)
   ├── cli.rs          process runner, elevation, cancellation, progress parsing
   ├── catalog.rs      Flatpak AppStream XML parser + cache
   ├── installed.rs    installed refs and update/remote queries
   ├── metadata.rs     INI metadata / permission token reader
   ├── permissions.rs  permission grouping and risk classification
   ├── remotes.rs      remote list/add/remove and local file handling
   ├── eol.rs          EOL / replacement markers
   └── error.rs        stable error kinds and messages
          │
          ├── flatpak CLI (only writer of Flatpak state)
          ├── read-only AppStream catalogs and active/metadata files
          └── ~/.cache/tux-store/flatpak/ (Tux Store's own parse cache)
```

### Why a separate `tux-flatpak` crate

- It keeps Flatpak parsing and process handling out of the generic secondary
  manager facade and easy to unit-test with fixtures.
- It is an rlib, not a new shared-library module: the existing host and module
  loading rules do not change.
- It uses only Rust dependencies already present in the workspace where
  possible (`serde`, `quick-xml`, `flate2`), so portable builds stay free of
  C-library requirements.
- `FlatpakManager` remains the only type exposed to the rest of the
  application. It implements the extended `SecondPackageManager` trait and
  converts adapter results into `tux-abi` DTOs.

### Ownership and threading

- `tux-search` handles read-only Flatpak requests on short-lived worker
  threads, like its existing package queries.
- `tux-install` owns all mutating Flatpak requests. It keeps one global busy
  flag shared with primary transactions so two package transactions never run
  at the same time, and it streams output/progress events.
- `tux-ui` only sends bus requests and renders answers/events. It never calls
  `FlatpakManager` directly and never blocks the UI thread.
- The adapter never holds a lock while a child process runs. Cancellation
  stores the child process handle and kills/reaps it on request.
- Answers carry the request generation/query so stale results can be dropped.

## 3. Trait and DTO changes (`tux-abi`)

Extend `crates/tux-abi/src/second_package_manager.rs` additively. Existing
`search`, `installed_list`, `install`, and `remove` stay available; new methods
have default implementations returning empty/unsupported so Snap and the
scaffold continue to compile.

### Types

Define in `tux-abi::second_package_manager`:

- `SecondPackageScope`: `User`, `System`, and optionally
  `Installation(String)` for named Flatpak installations. The first
  implementation must support `User` and `System`.
- `SecondPackageKind`: `App`, `Runtime`, `Addon`.
- `SecondPackageTarget`:
  - `manager: String` (`"flatpak"`)
  - `native_id: String` (application/runtime id, e.g. `org.mozilla.firefox`)
  - `kind: SecondPackageKind`
  - `arch: Option<String>`
  - `branch: Option<String>`
  - `origin: Option<String>` (remote name)
  - `scope: Option<SecondPackageScope>`
- `SecondInstallOptions`: target hints plus `scope`, `remote`, `branch`,
  `arch`, `runtime: bool`, `local_file: Option<PathBuf>`.
- `SecondRemoveOptions`: `scope`, `remove_unused: bool`,
  `delete_data: bool`.
- `SecondPackageDetails`: summary/description/developer, categories,
  keywords, icon/screenshot references, releases, URLs, verified metadata,
  bundle ref, remote list, installed scopes, permissions, add-ons, EOL fields,
  and available update.
- `SecondPermissionRow`: stable group id, title, summary, risk
  (`High`/`Medium`/`Low`), state (`Granted`/`Absent`), and detail items with
  raw token and human explanation. Include a `malformed: usize` count.
- `SecondUpdate`: target, old/new version, old/new commit, EOL/replacement
  info.
- `SecondRemote`: name, url, scope, gpg verification, disabled/options.
- `SecondLocalFile`: path, kind (`FlatpakRef`/`Bundle`/`FlatpakRepo`),
  parsed preview fields if available, and validation error.
- `SecondManagerCapabilities`: add default-false bits for `details`,
  `addons`, `remotes`, `updates`, `upgrade`, `local_install`, `repair`,
  `cleanup`, `launch`, and `permissions`. Flatpak returns all of them true
  only when the `flatpak` binary is present and usable.

### Trait methods

Add default methods:

- `details(&self, target: &SecondPackageTarget) -> Option<SecondPackageDetails>`
- `addons(&self, target: &SecondPackageTarget) -> Vec<Package>`
- `updates(&self) -> Vec<SecondUpdate>`
- `remotes(&self) -> Vec<SecondRemote>`
- `install_with(&self, request, options, emit) -> OperationHandle`
- `remove_with(&self, target, options, emit) -> OperationHandle`
- `update(&self, target, emit) -> OperationHandle`
- `upgrade_all(&self, scope, emit) -> OperationHandle`
- `refresh_catalogs(&self, scope, emit) -> OperationHandle`
- `add_remote(&self, request, emit) -> OperationHandle`
- `remove_remote(&self, name, scope, emit) -> OperationHandle`
- `local_install(&self, path, options, emit) -> OperationHandle`
- `repair(&self, scope, emit) -> OperationHandle`
- `cleanup_unused(&self, scope, emit) -> OperationHandle`
- `launch(&self, target) -> Result<(), SecondManagerError>`
- `kill(&self, target) -> Result<(), SecondManagerError>`

`SecondManagerError` is a small enum with stable variants:
`Unavailable`, `InvalidInput`, `NotFound`, `RemoteNotFound`, `CatalogMissing`,
`Cancelled`, `PermissionDenied`, `Unsupported`, and `CommandFailed { detail }`.
The UI never parses stderr; it renders the variant's user message and can
show the detail in the console/log.

`OperationHandle` gains optional cancellation support (`cancel()`), with a
default no-op for existing engines. A cancelled operation returns a non-zero
exit code and emits a clear "Cancelled" line.

### Package identity

- Application composite id: `flatpak:<application-id>`, for example
  `flatpak:org.mozilla.firefox`.
- Runtime/add-on composite id: `flatpak:runtime:<id>` so it cannot collide
  with an application id.
- A `Package` row from Flatpak carries the composite id in `name`, the remote
  or `flatpak` origin in `repo`, the friendly name in `pretty-name`, the
  installed state/version, and `update-available`. The full target (scope,
  arch, branch) is kept in the `Package`/detail metadata or supplied by the
  UI's selected installation; never infer scope from the id alone.
- If the same app is installed in both scopes, list both installation rows in
  details and make removal target the selected scope.

## 3.5 How Flatpak and distro packages are recognized as "the same app"

Software centers such as GNOME Software and KDE Discover do not match a
Flatpak app to its distro package by name. Package names are not
standardized across distros (`firefox` on Arch, `firefox-esr` on Debian), so
name-matching would be unreliable. Instead both match on the **AppStream
component id**, a stable identifier the upstream project chooses once (for
example `org.mozilla.firefox`) and that every packaging of that app —
distro package and Flatpak alike — ships in its own AppStream metadata file
(typically under `/usr/share/metainfo/` for the distro package, and inside
the Flatpak's exported metadata for the Flatpak build).

Tux Store should use the same approach for Flatpak/primary-manager
awareness, rather than inferring identity from the application name:

- When parsing a Flatpak AppStream catalog entry (section 4.3), keep its
  component `id` as the authoritative identity key, separate from the
  Flatpak application id used for install/remove (`org.mozilla.firefox` is
  usually the same string as the Flatpak app id, but they are not
  guaranteed to be identical, so treat them as distinct fields that happen
  to usually match).
- When a primary-manager package also ships AppStream metadata with a
  matching component id (read from the primary manager's own package
  metadata, outside this document's scope), the UI may present both as the
  same application with multiple install sources — similar to how GNOME
  Software/Discover show a source picker — without this crate performing
  any cross-matching itself. `tux-flatpak` only needs to expose the
  component id cleanly; any cross-source merge happens above it (in
  `tux-search` or the UI layer) and is out of scope for this phase.
- Never fall back to matching on the Flatpak app id against the primary
  package name as a heuristic; if no AppStream component id is available
  from both sides, treat them as unrelated rather than guessing.

## 4. Flatpak adapter (`tux-flatpak`)

### 4.1 Discovery and command execution

- Availability is `flatpak` in `PATH` (reuse `tux_abi::paths::in_path`) plus a
  successful `flatpak --version` probe. Cache the probe result for the process
  lifetime; re-probe only when the user asks to refresh status.
- Never run `flatpak` from `Default`/`Drop`/`create`; probe lazily when the
  Flatpak page or a Flatpak operation is opened.
- Run commands with `std::process::Command::new("flatpak")`, an argument
  vector, and no shell. Set `LC_ALL=C` and `LANG=C` for machine-readable
  output. Validate application ids, runtime ids, branch names, arch names,
  and remote names before passing them; reject strings starting with `-`.
- Read-only queries get a short timeout (for example 10 seconds) and capture
  stdout/stderr separately. Transactions have no arbitrary timeout but are
  cancellable; stream both stdout and stderr through a UTF-8-safe line splitter
  (reuse/move `Utf8Stream` and `LineSplitter` into `tux_abi::stream` if needed).
- Scope flags are always explicit:
  - user scope: `--user`, no elevation;
  - system scope: `--system`, elevated through the project's existing
    `pkexec` path when not already root. Never invoke a shell as root.
- For tests, inject the executable path/installation roots through a
  constructor or test-only environment hook. Production always uses `PATH`
  and real Flatpak roots.

### 4.2 Installations, catalogs, and cache

- Support the standard system and user installations. Discover catalog and
  metadata roots through Flatpak's own configuration/CLI where possible
  (`flatpak remotes`, `flatpak info --show-location`) and keep the path logic
  in one `InstallationRoots` module. Common roots are
  `/var/lib/flatpak` and `$XDG_DATA_HOME/flatpak` (default
  `~/.local/share/flatpak`), but do not scatter assumptions across the crate.
- AppStream catalogs are read from the active catalog of each enabled remote
  (`appstream.xml` or `appstream.xml.gz` under the remote's appstream
  directory). Parse with `quick-xml` + `flate2`, skip localized duplicates,
  and cap individual files (for example 32 MiB decompressed) so a corrupt or
  hostile catalog cannot exhaust memory.
- Refresh catalogs only on explicit user action with
  `flatpak update --appstream` per scope (system refresh uses elevation).
  After a successful refresh, invalidate the Flatpak parse cache and re-read.
- Cache parsed catalogs under `~/.cache/tux-store/flatpak/` keyed by remote,
  file path, mtime, and size. Respect `MemoryTick` pressure by dropping
  in-memory catalogs that are not currently displayed.
- No remote is contacted during startup or search. Search is local over
  cached catalogs plus installed data.

### 4.3 AppStream parser

Parse and expose:

- component type: desktop application, console application, add-on, and
  legacy desktop component; ignore non-app components;
- `id`, localized name/summary/description, developer, categories, keywords,
  icon, screenshots with captions, releases (version, date/timestamp, type,
  description), URLs, custom fields, verification metadata, and Flatpak
  `<bundle>` refs;
- add-on components with `<extends>` pointing at the parent application id;
- EOL/replacement custom metadata when present in the catalog.

Merge entries per application id and remote. Keep remote identity attached so
the UI can let the user choose a remote; do not silently pick one remote's
entry over another. If two remotes publish the same app, show both sources in
details and use the selected remote for installation.

### 4.4 Queries

- **Installed list:** ask Flatpak for applications and runtimes in both
  scopes using explicit columns (id, name, version, branch, arch, origin,
  installation/scope, size). Parse robustly; if a Flatpak version lacks a
  column or returns an unexpected shape, fall back to `flatpak info` for that
  ref and log the difference. Runtimes are marked as runtime rows and are not
  mixed into the main application list unless the user enables "show
  runtimes".
- **Search:** match the query against id, name, summary, description,
  keywords, and categories, case-insensitively, with the same normalization
  helpers used elsewhere in the store. Rank exact id/name matches first.
  Return catalog entries (with installed/update flags) and installed-only
  entries that are missing from the catalog. Support remote/scope filters and
  pagination in the UI.
- **Details:** combine catalog data, remote metadata, installed rows in all
  scopes, parsed permissions, add-ons, releases, and update/EOL status. If the
  catalog is missing, still show installed details from metadata rather than
  failing.
- **Updates:** use Flatpak's update query/remote metadata to list apps and
  runtimes with updates in each scope. Compare installed commit/version with
  the remote candidate when available. Include EOL/replacement markers.
- **Add-ons:** return add-on components whose `<extends>` matches the parent
  id, with installed state and resolved bundle/runtime ref. Installing an
  add-on uses that runtime ref, not the app-install path.
- **Remotes:** list remotes for both scopes with URL, options, and GPG
  verification state. See section 4.9 for how each remote operation
  (list/name lookup/add/remove/change URL) maps onto `flatpak` commands.
- **Local file preview:** recognize `.flatpakref` (INI fields `Name`,
  `Title`, `Url`, `RuntimeRepo`, `IsRuntime`, `GPGKey`), `.flatpak` bundles,
  and `.flatpakrepo` remote files. Validate path/extension and show the origin
  and trust implications before confirmation. Parsing a preview never installs
  or adds anything.

### 4.5 Transactions

All transactions run `flatpak` with `--noninteractive` and `-y` where
appropriate, explicit scope, and validated arguments. After success, refresh
the affected installed/update/catalog state; on failure, preserve the previous
state and surface the error.

- **Install from catalog:** resolve the app id (or friendly name through the
  catalog), remote, optional branch/arch, and scope. Run `flatpak install`
  with the resolved ref. Friendly names are never passed blindly to Flatpak.
  Emit started/status lines, progress, and completion.
- **Install local file:** `.flatpakref` uses `flatpak install --from <path>`;
  `.flatpak` uses `flatpak install <bundle>`; require explicit confirmation
  and show the file path. Never auto-add a remote from a `.flatpakref` without
  the user confirming the remote shown in the preview.
- **Remove:** resolve the installed target in the chosen scope (or the only
  scope where it is installed), then run `flatpak uninstall`. Keeping app
  data in `~/.var/app/<id>` is the default. Deleting data is an explicit
  checkbox/dialog choice and maps to Flatpak's data-deletion option; report
  cleanup failure without claiming the app is still installed. Optionally run
  `--unused` when the user requests dependency cleanup.
- **Update / upgrade:** update one target in its installed scope; upgrade all
  updates in the selected scope(s). Run EOL handling as described below.
  Updates never change scope silently.
- **Repair:** run Flatpak's repair operation for the selected installation
  scope. Warn that repair is installation-wide, not a single-app rollback.
- **Cleanup unused:** compute/list unused refs first when Flatpak supports it,
  show what will be removed, then run unused cleanup after confirmation.
- **Run / stop:** launch an installed app with `flatpak run <id>`; stop a
  running instance with Flatpak's kill operation when available. These are
  convenience actions and must not block the operation worker indefinitely.
- **Cancellation:** killing the child process must also reap it and terminate
  any `pkexec` wrapper process group. Emit a cancelled status and refresh
  state only if Flatpak reports a completed change.

### 4.6 Permissions

Read Flatpak metadata from installed `active/metadata` files and from remote
metadata output where available. Parse `[Context]`, `[Session Bus Policy]`,
`[System Bus Policy]`, and `[Environment]` entries into raw
`group=key:value` tokens.

Classify tokens into user-facing concerns:

- filesystem access (home, host, XDG folders, specific paths, persistent
  files, read-only/read-write/create modes, denials and conditions);
- devices (all, input, KVM, USB, DRI/GPU, shared memory);
- network access;
- display server (X11 versus Wayland) and audio/sockets;
- session bus and system bus policies (`talk`, `own`, `see`, named services);
- sandbox features (`devel`, `bluetooth`, `canbus`, `multiarch`, etc.);
- environment variables and IPC/shared memory;
- unknown/other groups and tokens.

Rules:

- Every row has a risk tier (`High`, `Medium`, `Low`) and state
  (`Granted`, `Absent`). Risk is based on isolation impact, not on whether the
  permission is common.
- Filesystem subpaths are narrower than the whole host/home tree; read-only
  access is lower risk than read-write/create; X11 is higher risk than
  Wayland; `own` bus names are higher risk than `talk`; system-bus access is
  higher risk than the equivalent session-bus access; `all` device access is
  high risk.
- Preserve unknown/malformed tokens instead of dropping them. Count malformed
  entries separately so a fully malformed metadata block is never displayed
  as "no permissions".
- Add absence rows for network, devices, and host files when the metadata
  does not request them, so the UI can say "No network access" rather than
  showing an empty panel.
- When an update is previewed, compare old and new metadata and show added
  (`+`) and removed (`-`) permissions before the user applies the update.

### 4.7 End-of-life and replacement

Read Flatpak's `EOL` and `EOLRebase`/replacement markers from remote metadata,
falling back to installed metadata.

- Show a persistent warning banner on the app detail and in update rows.
- If a replacement is published, show its id and offer the replacement flow.
  Prefer Flatpak's own rebase-capable update when it performs the replacement;
  otherwise offer install-replacement and remove-old as separate confirmed
  actions. Never delete application data automatically.
- An EOL ref without a replacement remains installable/updatable with a
  visible warning; do not block the user or hide the warning.
- Upgrade-all lists EOL apps first, reports replacement results, and continues
  with remaining upgrades if one replacement fails.

### 4.8 Error handling

Map failures to `SecondManagerError` and show short, actionable UI text:

- missing binary: "Flatpak is not installed. Run Set up Flatpak or install the
  flatpak package, then try again."
- no remotes: explain how to add a remote in Flatpak settings.
- missing/stale catalog: offer "Refresh catalogs" rather than an empty result.
- invalid id/path/remote: reject before spawning Flatpak.
- permission/polkit denied: say the operation was not started and no changes
  were made.
- cancelled: show cancelled status, not a generic failure.
- command failure: concise summary plus expandable/console stderr tail; log
  full details with the `tux-flatpak` target.

### 4.9 Remote management and install scope (CLI mapping)

This section spells out, at the `flatpak` command level, how `remotes.rs`
implements the remote CRUD operations already named in `SecondRemote` /
`add_remote` / `remove_remote` (section 3) and how install/remove pick
user vs. system scope (section 4.5). All commands here follow the same
rules as the rest of the adapter: no shell, explicit argv, explicit
`--user`/`--system`, elevation only for the system scope, and ids/names
validated before they reach `Command`.

**Listing remotes (and reading a remote's name/URL):**

- `flatpak remotes --user` and `flatpak remotes --system` list the remotes
  configured in each scope. Add `-d` (`--show-details`) to get name, title,
  URL, and options in one machine-parsable pass instead of issuing a
  follow-up query per remote.
- To read a single remote's name together with its URL,
  `flatpak remote-info --user <name>` (or `--system`) reports the remote's
  URL, title, and, when a ref is also given
  (`flatpak remote-info --user <name> <ref>`), that app's details from the
  remote without installing it. Populate `SecondRemote.name`/`url` from
  `remotes -d`, falling back to `remote-info` only when a single remote's
  live details are needed (for example right after `add_remote`, to confirm
  what was actually registered).
- Prefer `flatpak remotes --user --columns=name,title,url,options` (or the
  closest stable column set the installed Flatpak version supports) over
  scraping the human-readable table; fall back to the default table format
  and a tolerant line parser if `--columns` is unavailable on older
  Flatpak releases, per the robustness rule in section 4.4.

**Adding a remote:**

- From a name and URL: `flatpak remote-add --user <name> <url>` (or
  `--system`). Add `--no-gpg-verify` only when the user explicitly
  disables GPG verification in the add-remote dialog (default is verified);
  never pass it silently.
- From a `.flatpakrepo` file: `flatpak remote-add --user <name> <path-or-url>`
  also accepts a `.flatpakrepo` file/URL directly, reading the name, URL and
  GPG key from it; show the parsed title/URL from the file in the
  confirmation dialog before running the command (same preview-then-confirm
  rule as `.flatpakref`/`.flatpak` local files in section 4.5).
- `add_remote` validates the chosen name (alphanumeric plus `-`/`_`/`.`,
  not empty, not already in use in that scope) and the URL scheme
  (`https://` or a trusted local `file://` path for the `.flatpakrepo`
  case) before building argv.

**Removing a remote:**

- `flatpak remote-delete --user <name>` (or `--system`). Flatpak refuses to
  delete a remote that still has installed refs unless `--force` is given;
  the adapter does not pass `--force` automatically. Instead, `remove_remote`
  first checks (or lets the `CommandFailed` error from a first attempt
  indicate) that the remote is in use, and surfaces a UI choice: cancel, or
  confirm removing the remote together with everything installed from it
  (which then runs the per-app `remove` transactions first, or passes
  `--force` only after that explicit second confirmation — never on the
  first click).

**Changing a remote's URL:**

- Flatpak has no dedicated "edit remote" subcommand; the adapter implements
  "change URL" as `flatpak remote-modify --user <name> --url=<new-url>`
  (or `--system`), which Flatpak supports for updating a remote's URL (and
  other options such as `--title=`, `--no-gpg-verify`/`--gpg-verify`) in
  place without removing and re-adding it, so existing installed refs and
  their origin tracking are preserved.
- After a successful `remote-modify`, treat the remote's catalog as stale
  and invalidate its cached AppStream entry (section 4.2) so the next
  catalog read reflects the new URL; do not assume the old cached catalog
  still applies.

**Install scope — user vs. system:**

- Scope is always explicit and chosen by the caller (UI selection, or
  `config.flatpak.default_scope` from section 6 when the UI has not shown a
  picker), never inferred from whether the process is already root.
- To install for the current user only (no elevation, data under
  `~/.local/share/flatpak`): `flatpak install --user <remote> <app-id>`.
- To install system-wide for all accounts on the machine (under
  `/var/lib/flatpak`, needs elevation): `flatpak install --system <remote>
  <app-id>`, run through the project's existing `pkexec` path exactly as
  described in section 4.1 — the adapter elevates only this one `flatpak`
  invocation, never a shell.
- The same `--user`/`--system` flag is threaded through every other
  mutating command for that target (`update`, `uninstall`, `repair`, the
  unused-cleanup command) so an app installed in one scope is never
  silently operated on in the other; section 3's `SecondPackageTarget.scope`
  and `SecondRemoveOptions.scope` are what the UI sets to make this
  explicit per request.
- When an app is installed in both scopes at once, treat the two as
  separate installed rows (already required by section 3's "package
  identity" rules) rather than collapsing them, so update/remove always act
  on the scope the user picked.

## 5. Message bus additions

Add source-aware messages in `crates/tux-abi/src/message.rs`, with
`#[serde(default)]` on new fields and stable internal tags. Do not change the
meaning of existing primary-manager messages.

### Read-only requests (UI → search) and answers

- `SecondSearchRequested { manager, query, generation }` →
  `SecondSearchReady { manager, query, generation, packages }`
- `SecondDetailsRequested { manager, target, generation }` →
  `SecondDetailsReady { manager, target, details, error }`
- `SecondInstalledRequested { manager, generation }` →
  `SecondInstalledReady { manager, packages, error }`
- `SecondUpdatesRequested { manager, generation }` →
  `SecondUpdatesReady { manager, updates, error }`
- `SecondAddonsRequested { manager, target }` →
  `SecondAddonsReady { manager, target, packages }`
- `SecondRemotesRequested { manager }` →
  `SecondRemotesReady { manager, remotes, error }`
- `SecondStatusRequested { manager }` →
  `SecondStatusReady { manager, available, implemented, enabled, error }`

`tux-search` answers these by looking up the manager in the secondary
registry, calling the trait, and publishing the answer. It keeps a small
cache of catalogs/details and clears Flatpak entries on
`SecondOperationFinished`, `ClearIconCache`, memory pressure, and manager
enable/change events. The existing `Unsupported` mechanism is used when the
build has no Flatpak feature.

### Transaction requests (UI → install) and events

- `SecondInstallRequested { manager, request, options }`
- `SecondRemoveRequested { manager, target, options }`
- `SecondUpdateRequested { manager, target }`
- `SecondUpgradeRequested { manager, scope }`
- `SecondRefreshCatalogsRequested { manager, scope }`
- `SecondRemoteAddRequested { manager, name, url, scope, gpg_verify }`
- `SecondRemoteRemoveRequested { manager, name, scope }`
- `SecondLocalInstallRequested { manager, path, options }`
- `SecondRepairRequested { manager, scope }`
- `SecondCleanupRequested { manager, scope }`
- `SecondRunRequested { manager, target }`
- `SecondKillRequested { manager, target }`
- `SecondCancelRequested { manager, operation_id }`

Events:

- `SecondOperationStarted { manager, operation_id, action, target, scope }`
- `SecondOperationOutput { manager, operation_id, text }`
- `SecondOperationProgress { manager, operation_id, fraction }`
- `SecondOperationFinished { manager, operation_id, action, target, success,
  exit_code, error }`

`tux-install` assigns `operation_id`, enforces the shared busy flag, runs the
trait method on a worker, maps `TxEvent` to the events above, clears busy
before publishing `Finished`, and emits `fraction = 1.0` on success. If busy,
it rejects with a failed `SecondOperationFinished` and a clear output line.
Every operation runs through this path, including catalog refresh and remote
changes, so the UI has one progress model.

### UI state and stale answers

- Keep a generation counter per manager/query; ignore answers whose
  generation is not current.
- Clear `SecondSearchReady`/details when the query or selected app changes.
- On `SecondOperationFinished`, refresh installed/updates/details and clear
  affected caches. Do not optimistically mark an app installed before success.

## 6. Configuration and cache

Extend `tux_abi::config::Config` with a defaulted `flatpak` section so old
`config.json` files continue to parse:

```json
{
  "dark": true,
  "engine": "direct",
  "reduce_motion": false,
  "detailed_log": false,
  "flatpak": {
    "enabled": true,
    "default_scope": "user",
    "show_screenshots": true,
    "include_in_search": true
  }
}
```

- `enabled`: whether the Flatpak surfaces are active when the feature is
  compiled in and `flatpak` is available. Default `true`; disabling hides the
  Flatpak page and excludes it from search/updates but keeps the Settings
  entry so it can be re-enabled.
- `default_scope`: `"user"` (default, no elevation) or `"system"`.
- `show_screenshots`: whether detail pages fetch/show remote screenshots.
- `include_in_search`: whether global search includes Flatpak results; the
  dedicated Flatpak page always searches Flatpak when enabled.

Use the existing config load/save helpers and add a backward-compatibility
test with an old config missing the `flatpak` key. Do not put Flatpak state
(installed lists, remote data) in `config.json`; those are live queries and
caches.

Cache layout:

- `~/.cache/tux-store/flatpak/catalog/<hash>.json` — parsed AppStream cache,
  keyed by source path/mtime/size.
- `~/.cache/tux-store/flatpak/meta/` — optional parsed metadata cache, same
  invalidation rule.
- No cache is authoritative: deleting it must only cost a re-parse.

## 7. UI design

### Settings → Second package managers → Flatpak

Replace the placeholder scaffold page with a real manager page:

- status row: Flatpak installed/not installed, build feature enabled/disabled,
  enabled toggle, default scope selector;
- **Set up Flatpak** card/action when the binary is missing, opening the
  existing setup add-on; hide or mark completed once Flatpak and at least one
  remote are available;
- **Refresh catalogs** action for user/system scope with progress;
- **Remotes** section: list system/user remotes, add remote (name, URL or
  `.flatpakrepo`, scope, GPG verification), remove remote with confirmation;
- **Maintenance** actions: repair installation, clean unused refs, with
  warnings/confirmations;
- **Screenshots** and **Include in global search** toggles;
- errors shown inline with retry/setup actions; detailed stderr goes to the
  console/log.

### Flatpak page (main navigation)

Show a top-level **Flatpak** entry when the feature is compiled, enabled, and
the binary is available. Use a simple internal tab/segment layout:

1. **Discover** — search box, category/sidebar filters derived from AppStream
   categories, featured/collections if the catalog provides them, app cards.
   Empty catalog state points to Refresh catalogs; no remotes state points to
   remotes settings.
2. **Installed** — installed apps (and optional runtime filter), scope badge,
   update badge, search/filter, remove action.
3. **Updates** — apps/runtimes with updates, EOL warnings, update-one and
   upgrade-all actions with scope selection.

### App detail view

- Header: icon, friendly name, application id, summary, developer, verified
  badge, remote and installed-scope chips, EOL banner.
- Description, categories, links, screenshots (only when enabled and
  available), release history.
- Actions: Install (choose remote/scope when ambiguous), Update, Remove
  (choose scope if installed in both; optional remove-unused/delete-data),
  Open/Run, Stop. Disable conflicting actions while an operation runs.
- Permissions summary grouped by concern/risk with a "View permissions"
  expandable/dialog; show absent rows and malformed warning.
- Add-ons section for parent apps with install/remove actions; use runtime
  install path.
- Local file view for `.flatpakref`/`.flatpak`: filename, parsed origin/title,
  trust warning, scope choice, Install button.

### Cross-surface integration

- **Global search:** when `flatpak.enabled` and `include_in_search`, send a
  parallel `SecondSearchRequested`; render results with a Flatpak source badge
  and remote name, and open the Flatpak detail view. Dropping/stale Flatpak
  answers must not replace primary results.
- **Installed:** add a source filter or a Flatpak section fed by
  `SecondInstalledRequested`; do not mix Flatpak rows into primary removal
  commands.
- **Updates:** include Flatpak updates when enabled/available; a combined
  "Update all" runs the primary update flow and the Flatpak upgrade flow
  sequentially, never concurrently. If Flatpak is unavailable, skip it with a
  non-blocking notice rather than failing the primary update.
- **Progress and console:** reuse the existing progress card/console overlay;
  label operations with "Flatpak" and target, show percentage/status, and
  allow cancel where supported. Refresh state after completion.
- **Icons/screenshots:** extend thumbnail requests with a source field or add
  Flatpak-specific request messages; key caches by source + id so Flatpak and
  distro packages with similar names cannot collide. Do not fetch screenshots
  unless the detail view is open and the setting is enabled.

## 8. Build, packaging, and security

- Keep the `flatpak` feature on `tux-second-package-manager` and
  `second-flatpak` on `tux-prime-package-manager`; `build.sh
  --with-second-managers=flatpak` must enable them. Add/update the feature
  matrix and `--list-backends` output if needed.
- With the feature off, `tux-flatpak` is not compiled and
  `tux-backend-marker:flatpak` must not appear in any binary; with the feature
  on, `packaging/verify-build.sh` must find the marker. No `DT_NEEDED` entry
  for `libflatpak`/OSTree may appear in any artifact.
- Do not add `flatpak` as a hard build or runtime dependency of the base
  package. Package metadata may list it as an optional dependency (for
  example an optdepends entry for Flatpak support). The shipped setup add-on
  remains the explicit way to install `flatpak` and add remotes.
- Security rules:
  - no shell interpolation; fixed executable plus validated argv;
  - elevate only the exact `flatpak` command for system scope;
  - validate ids, remote names, branches, architectures, and file paths;
  - show file origin and require confirmation before local install/remote add;
  - never write inside Flatpak installation directories; only Flatpak writes
    there;
  - cap catalog file sizes and parsed entry counts; never panic on malformed
    XML/INI/CLI output;
  - never log secrets/GPG key material; log command failures with safe
    truncation.

## 9. Implementation plan and file map

Implement in phases so each phase is testable without a live Flatpak:

### Phase 1 — Domain and adapter foundations

- Add DTOs, error enum, capability bits, and default trait methods in
  `crates/tux-abi/src/second_package_manager.rs`; extend `OperationHandle`
  cancellation; add message variants in `crates/tux-abi/src/message.rs` and
  config fields/tests in `crates/tux-abi/src/config.rs`.
- Add `crates/tux-flatpak` to the workspace with `error`, `cli`, `catalog`,
  `metadata`, `permissions`, `installed`, `remotes`, `eol` modules and fixture
  tests.
- Wire `FlatpakManager` in `crates/tux-second-package-manager/src/flatpak/`
  to the new crate and feature; update registry/build feature wiring.

### Phase 2 — Read-only queries and Settings/Flatpak page

- Implement installed list, catalog loading/cache, search, details, updates,
  add-ons, remotes, status.
- Add search-module handlers and UI state/messages; build Settings Flatpak
  page and Flatpak discover/installed/updates views with loading/empty/error
  states.
- Add status probe, refresh-catalogs request, and setup entry completion
  logic.

### Phase 3 — Transactions and progress

- Implement install (catalog/local), remove, update, upgrade, repair, cleanup,
  remote add/remove, launch/kill, cancellation, elevation, progress parsing.
- Add install-module handlers and shared busy lock; add UI confirmations,
  operation progress/console integration, and post-operation refresh.

### Phase 4 — Rich details and cross-surface integration

- Permissions parser/classifier and update diff UI; add-ons UI; EOL/replacement
  flows; local file preview.
- Global search, Installed filter/section, Updates integration, icons and
  screenshots source support, memory-pressure cache shedding.

### Suggested file map

- `crates/tux-flatpak/src/lib.rs` — public adapter API and `FlatpakPaths`.
- `crates/tux-flatpak/src/cli.rs` — command builder/runner, elevation,
  timeouts, cancellation, progress/line parsing.
- `crates/tux-flatpak/src/catalog.rs` — AppStream parser, merge, cache.
- `crates/tux-flatpak/src/installed.rs` — list/info/updates/remotes queries.
- `crates/tux-flatpak/src/metadata.rs` — INI metadata reader.
- `crates/tux-flatpak/src/permissions.rs` — token parser/classifier/rows/diff.
- `crates/tux-flatpak/src/remotes.rs` — remote operations and local files.
- `crates/tux-flatpak/src/eol.rs` — EOL/replacement parsing and helpers.
- `crates/tux-second-package-manager/src/flatpak/mod.rs` — trait adapter.
- `crates/tux-search/src/flatpak.rs` (or handlers in `lib.rs`) — bus queries.
- `crates/tux-install/src/flatpak.rs` (or handlers in `lib.rs`) — transactions.
- `crates/tux-ui/src/state.rs`, `convert.rs`, `settings_nav.rs`, new Slint
  files for Flatpak page/detail/dialogs; `crates/tux-ui/ui/*.slint`.
- Tests alongside each module and fixture directories under the crate's
  `tests/fixtures/`.

## 10. Testing and acceptance checklist

### Automated

- **Unit tests:** AppStream XML/gzip parsing (including malformed/truncated
  input), metadata INI parsing, permission grouping/risk/absence/malformed
  handling, EOL/replacement parsing, `.flatpakref` parsing, composite ids,
  command argv/elevation decisions, config backward compatibility, message
  serde round-trips.
- **Fake CLI integration tests:** a temporary executable/script (injected
  path) that records argv and returns fixtures for installed lists, search
  updates, remotes, info, errors, cancellation, and progress output. Assert
  scope flags, no shell, elevation only for system scope, cancellation kills
  and reaps, errors map to stable variants.
- **UI/state tests:** stale search/details answers are ignored, one operation
  at a time, Flatpak results do not overwrite primary results, operation
  completion refreshes the right models.
- **Build checks:** `cargo test` for `tux-flatpak` and
  `tux-second-package-manager --features flatpak`, workspace tests, and
  `./build.sh --dry-run --with-second-managers=flatpak`. Verify the marker is
  absent when the feature is off and present when on; check no
  `libflatpak`/OSTree dynamic dependency.
- **Live/manual tests** are opt-in only (`TUX_FLATPAK_LIVE=1` or a documented
  manual script); CI never requires Flatpak or network access.

### Acceptance checklist

- [ ] Base build without the feature and without `flatpak` behaves exactly as
      before; no startup Flatpak process is spawned.
- [ ] Settings → Second package managers → Flatpak shows status, enable/scope/
      screenshot/search toggles, setup entry when missing, refresh catalogs,
      remotes, repair, and cleanup.
- [ ] With Flatpak installed, catalogs load from cache; search and categories
      work offline; explicit refresh updates them with progress.
- [ ] Installed apps/runtimes and updates are listed for both scopes with
      correct scope badges.
- [ ] Install/remove/update/upgrade/repair/cleanup work with live output,
      progress, success/failure handling, and cancellation; system scope uses
      elevation and user scope does not.
- [ ] Removing an app keeps data by default; deleting data requires explicit
      confirmation.
- [ ] Remotes can be listed, added (including `.flatpakrepo`), and removed;
      local `.flatpakref` and `.flatpak` files install only after preview and
      confirmation.
- [ ] Details show permissions grouped by concern/risk (with absent and
      malformed states), add-ons with runtime install/remove, releases,
      screenshots, and EOL/replacement warnings.
- [ ] Global search/Installed/Updates integrate Flatpak without breaking
      primary manager flows; unavailable Flatpak never blocks primary updates.
- [ ] Errors for missing Flatpak, no remotes, stale catalog, invalid input,
      permission denial, cancellation, and command failure are clear and
      actionable.
- [ ] All automated tests pass; no `libflatpak`/OSTree dependency; feature-off
      and feature-on marker checks pass.