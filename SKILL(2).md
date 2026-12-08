---
name: dnf-expert
description: Complete expert guide to the DNF package manager (dnf, dnf4, dnf5, yum, microdnf) on Fedora, RHEL, CentOS Stream, Rocky Linux, AlmaLinux, Oracle Linux and Amazon Linux 2023. Use this skill whenever the user asks about searching, finding, installing, removing, upgrading, downgrading or inspecting packages with dnf or yum; repositories (EPEL, CRB, RPM Fusion, COPR); modules and streams; groups; history/undo/rollback; dependency problems; GPG errors; cache/metadata issues; versionlock; automatic updates; offline or system upgrades; dnf.conf; writing scripts or Dockerfiles that use dnf; or migrating from yum to dnf or dnf4 to dnf5; also when the user asks what dnf output looks like or how to read it. Also trigger on Arabic/Egyptian phrasing such as "ابحث في الباكيدجات", "نزل باكيدج", "امسح باكيدج", "الريبو", "حدث السيستم", "dnf مش شغال", "باكيدج مش لاقيه", even if the user never says "dnf" explicitly but is on a Red Hat-family Linux. Do NOT use for apt/dpkg (Debian/Ubuntu), pacman, zypper, or Homebrew.
---

# DNF Expert

A complete reference and decision guide for the DNF package manager. Use it to answer questions, build exact commands, debug failures, and write safe automation.

## How to respond (read first)

1. **Reply in the user's language.** If the user writes Egyptian/Arabic, answer in the same dialect and tone, but keep commands, flags, package names and file paths in English inside code blocks.
2. **Give the command first, explanation second.** Users usually want something to paste. Show the command, then one or two lines on what it does.
3. **Identify the environment when it matters.** Differences between dnf4 and dnf5, and between RHEL-family versions, change flags and output. If unclear, give the common command and mention the difference. Do not interrogate the user before answering.
4. **Prefer read-only commands first** (`search`, `info`, `list`, `provides`, `repoquery`, `history`) before anything that changes the system.
5. **Warn before risky actions**: `--allowerasing`, `remove` on core packages, `--nogpgcheck`, `rpm -e --nodeps`, `dnf history rollback`, `system-upgrade`, enabling third-party repos.
6. **Never recommend `--nogpgcheck` or `gpgcheck=0` as a fix** unless explaining it is insecure and the user understands the risk. Fix the key instead.
7. **Never use `rpm -e --nodeps`** or `rpm -Uvh --force --nodeps` as a routine fix; it can break the system.
8. When the user asks how output looks, or when it helps them verify results, show a labeled sample from Section 1A.
9. Commands that modify the system need root: use `sudo`. Mention it once, then include `sudo` in examples.

## Quick identity map

| Distro / version | Default tool | Notes |
|---|---|---|
| Fedora 22 to 40 | dnf (dnf4) | `yum` is a symlink to `dnf` |
| Fedora 41+ | dnf5 | `dnf` points to dnf5 |
| RHEL / CentOS Stream / Rocky / Alma 8, 9 | dnf4 | `yum` is a symlink to `dnf` |
| RHEL / Rocky / Alma 10 | dnf4-style `dnf` | verify with `dnf --version` |
| CentOS 7 / RHEL 7 | **yum**, not dnf | dnf is not default; use yum syntax |
| Amazon Linux 2023 | dnf | AL2 uses yum |
| Minimal containers (UBI minimal) | microdnf | reduced feature set, see Containers section |

Check what the user has:
```bash
dnf --version
rpm -q dnf dnf5 yum 2>/dev/null
cat /etc/os-release
```

---

# 1. Searching for packages (the most common question)

## 1.1 `dnf search`
```bash
dnf search nginx                 # name and summary only
dnf search all nginx             # name, summary, description, URL (more results)
dnf search nginx apache          # packages matching ANY keyword (dnf4)
dnf search all web server        # "all" matches any keyword across all fields
```
Notes:
- Default search looks at **name and summary** only. Use `all` to include description and URL.
- Search is case-insensitive and matches substrings.
- Output groups into "Name Exactly Matched" and "Name & Summary Matched" sections (dnf4).
- In dnf4, multiple keywords are OR-ed by default for `search all`; use `grep` to refine:
  ```bash
  dnf search all database | grep -i postgres
  ```
- dnf5 changed `search` slightly (more options, `--limit-results`, `--exact`). Check `dnf5 search --help`.

## 1.2 `dnf info`
```bash
dnf info nginx                   # installed and available versions
dnf info installed nginx         # only the installed one
dnf info available nginx         # only available
dnf info --showduplicates nginx  # (dnf4: via list) see all versions
```
Shows: Name, Version, Release, Architecture, Size, Source (SRPM), Repository, Summary, URL, License, Description.

## 1.3 `dnf list`
```bash
dnf list                         # everything installed + available
dnf list installed               # installed
dnf list available               # available, not installed
dnf list updates                 # packages with updates (alias: dnf list --upgrades)
dnf list extras                  # installed but not in any enabled repo
dnf list obsoletes
dnf list recent                  # recently added to repos
dnf list "python3*"              # glob pattern (quote it!)
dnf list "*-devel" | grep ssl
dnf list --showduplicates kernel # all versions in repos
dnf list --installed | wc -l     # count installed
```
Always **quote globs** so the shell doesn't expand them.

## 1.4 `dnf provides` / `whatprovides` (find the package that has a file or command)
```bash
dnf provides /usr/bin/htop
dnf provides "*/bin/htop"        # when you do not know the full path
dnf provides "*/libssl.so.3"
dnf provides "pkgconfig(openssl)"
dnf provides "perl(Data::Dumper)"
dnf provides "/usr/bin/semanage"
dnf whatprovides ss              # same as provides
```
Typical use: a program says "command not found" or "cannot find header/library", so find which package ships it.

Common examples:
```bash
dnf provides "*/bin/ifconfig"    # net-tools
dnf provides "*/bin/dig"         # bind-utils
dnf provides "*/bin/semanage"    # policycoreutils-python-utils
dnf provides "*/bin/killall"     # psmisc
dnf provides "*/bin/netstat"     # net-tools
dnf provides "*/bin/wget"
dnf provides "*/include/openssl/ssl.h"   # openssl-devel
```

## 1.5 `dnf repoquery` (the most powerful query tool)
```bash
dnf repoquery nginx                          # matching available packages
dnf repoquery --installed                    # installed packages
dnf repoquery --userinstalled                # explicitly installed by user
dnf repoquery -l nginx                       # list files in a package (--list)
dnf repoquery --requires nginx               # what nginx needs
dnf repoquery --whatrequires openssl-libs    # what needs openssl-libs (reverse deps)
dnf repoquery --provides nginx               # what nginx provides
dnf repoquery --whatprovides "libc.so.6"
dnf repoquery --conflicts nginx
dnf repoquery --obsoletes nginx
dnf repoquery --location nginx               # download URL
dnf repoquery --info nginx                   # same info as dnf info
dnf repoquery --changelog nginx | head -50
dnf repoquery --qf "%{name}-%{version}-%{release}.%{arch} %{reponame}" nginx
dnf repoquery --upgrades                     # packages with updates
dnf repoquery --extras                       # not in any repo
dnf repoquery --unneeded                     # dependencies no longer needed (dnf4)
dnf repoquery --duplicates                   # multiple versions installed
dnf repoquery --recent
dnf repoquery --source nginx                 # source RPM name
dnf repoquery --srpm
dnf repoquery --deplist nginx                # dependency tree summary
```
Useful query-format tags: `%{name} %{version} %{release} %{arch} %{reponame} %{summary} %{size} %{buildtime} %{installtime}`.

## 1.6 Search a specific repo only
```bash
dnf --repoid=epel search htop
dnf --disablerepo="*" --enablerepo="epel" list available
dnf repoquery --repo=baseos --qf "%{name}" | sort | head
```

## 1.7 Searching groups and modules
```bash
dnf group list
dnf group list hidden
dnf group info "Development Tools"
dnf module list
dnf module list nodejs
dnf module info nodejs:20
```

## 1.8 Decision table: "How do I find...?"

| I want to... | Use |
|---|---|
| find a package by keyword | `dnf search all keyword` |
| know which package provides a command/file/library | `dnf provides "*/name"` |
| see details of a known package | `dnf info pkg` |
| see files a package installs | `dnf repoquery -l pkg` (or `rpm -ql pkg` if installed) |
| see which package owns an installed file | `rpm -qf /path/to/file` |
| see what depends on a package | `dnf repoquery --whatrequires pkg` |
| list all versions available | `dnf list --showduplicates pkg` |
| see if a package is installed | `rpm -q pkg` or `dnf list installed pkg` |
| find "-devel" package for a header | `dnf provides "*/header.h"` |
| see which repo a package comes from | `dnf info pkg` (field "From repo" / "Repository") |

---

# 1A. What the output looks like (search methods with sample output)

All outputs below are **illustrative samples** (Rocky/Alma 9 style, dnf4 unless stated). Exact versions, repo names, spacing and wording vary by distro, release and dnf version. When showing a user what to expect, label it "example output" and never present it as exact.

## 1A.1 Anatomy of a package name

```
nginx-2:1.24.0-1.el9.x86_64
  |    |   |     |    |
  |    |   |     |    +-- architecture (x86_64, aarch64, noarch, i686)
  |    |   |     +------- release / build tag (el9 = Enterprise Linux 9, fc41 = Fedora 41)
  |    |   +------------- version (upstream version)
  |    +----------------- epoch (optional; overrides version ordering)
  +---------------------- name
```
In listings, `name.arch` is shown first, then `[epoch:]version-release`, then the repo.
An `@` before the repo name (e.g. `@appstream`, `@anaconda`) means **installed** and tells you the repo it came from.

## 1A.2 Every output starts with a metadata line (dnf4)
```
Last metadata expiration check: 0:23:41 ago on Mon 07 Dec 2026 10:15:02 AM EET.
```
Meaning: dnf used cached metadata, which is X minutes old. Not an error. Force fresh metadata with `--refresh`. When metadata is old enough to refresh, you'll instead see download lines:
```
Rocky Linux 9 - BaseOS                          3.2 MB/s | 2.3 MB     00:00
Rocky Linux 9 - AppStream                       5.1 MB/s | 8.4 MB     00:01
Extra Packages for Enterprise Linux 9 - x86_64  4.0 MB/s |  20 MB     00:05
```

dnf5 shows this instead:
```
Updating and loading repositories:
 Rocky Linux 9 - BaseOS                 100% |   2.1 MiB/s |   2.3 MiB |  00m01s
Repositories loaded.
```

## 1A.3 `dnf search nginx` (name and summary)

dnf4:
```
$ dnf search nginx
Last metadata expiration check: 0:12:34 ago on Mon 07 Dec 2026 10:15:02 AM EET.
=============================== Name Exactly Matched: nginx ===============================
nginx.x86_64 : A high performance web server and reverse proxy server
=============================== Name & Summary Matched: nginx =============================
nginx-all-modules.noarch : A meta package that installs all available Nginx modules
nginx-core.x86_64 : Nginx minimal core
nginx-filesystem.noarch : The basic directory layout for the Nginx server
nginx-mod-http-image-filter.x86_64 : Nginx HTTP image filter module
nginx-mod-mail.x86_64 : Nginx mail modules
nginx-mod-stream.x86_64 : Nginx stream modules
```
How to read it:
- Section 1 "Name Exactly Matched": the package name equals your keyword. Usually what you want.
- Section 2 "Name & Summary Matched": the keyword appears in the name or one-line summary.
- Each line: `name.arch : summary`. **No version and no repo** in search output; use `dnf info` for those.

dnf5 (approximate layout):
```
$ dnf search nginx
Updating and loading repositories:
Repositories loaded.
Matched fields: name (exact)
 nginx.x86_64   A high performance web server and reverse proxy server

Matched fields: name, summary
 nginx-core.x86_64                   Nginx minimal core
 nginx-filesystem.noarch             The basic directory layout for the Nginx server
 nginx-mod-http-image-filter.x86_64  Nginx HTTP image filter module
```

No results (dnf4):
```
$ dnf search nonexistentpkg
Last metadata expiration check: 0:05:12 ago on Mon 07 Dec 2026 10:15:02 AM EET.
No matches found.
```

## 1A.4 `dnf search all web server` (name, summary, description, URL)
```
$ dnf search all "reverse proxy"
Last metadata expiration check: 0:20:05 ago on Mon 07 Dec 2026 10:15:02 AM EET.
=========================== Summary & Description Matched: reverse proxy ===========================
nginx.x86_64 : A high performance web server and reverse proxy server
haproxy.x86_64 : HAProxy reverse proxy for high availability environments
squid.x86_64 : The Squid proxy caching server
varnish.x86_64 : High-performance HTTP accelerator
=============================== Name & Summary Matched: reverse proxy ===============================
...
=============================== Description & URL Matched: reverse proxy ============================
...
```
Section headings you may see in dnf4 (they tell you **where** the keyword matched):

| Heading | Matched in |
|---|---|
| `Name Exactly Matched` | package name is exactly the keyword |
| `Name & Summary Matched` | name and one-line summary |
| `Name Matched` / `Summary Matched` | only that field |
| `Description & URL Matched` | long description and project URL |

Quoting: multi-word keywords need quotes (`"reverse proxy"`); without quotes each word is a separate keyword and results are combined.

## 1A.5 `dnf search ... | grep` (narrowing)
```
$ dnf search all database | grep -i postgres
postgresql.x86_64 : PostgreSQL client programs
postgresql-server.x86_64 : The programs needed to create and run a PostgreSQL server
postgresql-contrib.x86_64 : Extension modules distributed with PostgreSQL
```
Note: grep also hides the `=====` section headers. That is normal.

## 1A.6 `dnf info nginx`
Available (not installed):
```
$ dnf info nginx
Last metadata expiration check: 0:31:10 ago on Mon 07 Dec 2026 10:15:02 AM EET.
Available Packages
Name         : nginx
Epoch        : 2
Version      : 1.24.0
Release      : 1.el9
Architecture : x86_64
Size         : 36 k
Source       : nginx-1.24.0-1.el9.src.rpm
Repository   : appstream
Summary      : A high performance web server and reverse proxy server
URL          : https://nginx.org
License      : BSD
Description  : Nginx is a web server and a reverse proxy server for HTTP, SMTP, POP3
             : and IMAP protocols, with a strong focus on high concurrency,
             : performance and low memory usage.
```
Installed:
```
Installed Packages
Name         : nginx
Epoch        : 2
Version      : 1.24.0
Release      : 1.el9
Architecture : x86_64
Size         : 62 k
Source       : nginx-1.24.0-1.el9.src.rpm
Repository   : @System
From repo    : appstream
Summary      : A high performance web server and reverse proxy server
...
```
Key differences: installed shows `Installed Packages`, `Repository : @System` and a **From repo** line (the real origin). Available shows `Available Packages` and the repo in `Repository`.
If both are present you get **both blocks** (Installed then Available) when an upgrade exists.
Not found:
```
Error: No matching Packages to list
```

## 1A.7 `dnf list` family
```
$ dnf list installed | head
Installed Packages
NetworkManager.x86_64            1:1.46.0-26.el9_4      @baseos
bash.x86_64                      5.1.8-9.el9            @anaconda
coreutils.x86_64                 8.32-36.el9            @baseos
```
```
$ dnf list available "nginx*"
Available Packages
nginx.x86_64                     2:1.24.0-1.el9         appstream
nginx-core.x86_64                2:1.24.0-1.el9         appstream
nginx-filesystem.noarch          2:1.24.0-1.el9         appstream
```
```
$ dnf list "python3*" 
Installed Packages
python3.x86_64                   3.9.18-1.el9           @baseos
Available Packages
python3-devel.x86_64             3.9.18-1.el9           appstream
```
Columns: `name.arch`  |  `[epoch:]version-release`  |  `@repo` (installed) or `repo` (available).
Sections: `Installed Packages`, `Available Packages`, `Upgraded Packages` / `Available Upgrades`, `Extra Packages`.

`--showduplicates` shows every version:
```
$ dnf list --showduplicates nginx
Available Packages
nginx.x86_64     2:1.20.1-14.el9        appstream
nginx.x86_64     2:1.22.1-4.el9         appstream
nginx.x86_64     2:1.24.0-1.el9         appstream
```
`dnf list updates`:
```
Available Upgrades
kernel.x86_64          5.14.0-503.14.1.el9_5      baseos
openssl.x86_64         1:3.2.2-6.el9_5            baseos
```
`dnf list extras`:
```
Extra Packages
google-chrome-stable.x86_64    131.0.6778.85-1    @google-chrome
```
(Installed but not in any enabled repo.)

Nothing found:
```
Error: No matching Packages to list
```

## 1A.8 `dnf provides` (find the package owning a file, command or library)
```
$ dnf provides "*/bin/htop"
Last metadata expiration check: 0:44:02 ago on Mon 07 Dec 2026 10:15:02 AM EET.
htop-3.3.0-1.el9.x86_64 : Interactive process viewer
Repo        : epel
Matched from:
Filename    : /usr/bin/htop
```
Multiple matches show several blocks (one per package/version) like:
```
bind-utils-32:9.16.23-24.el9.x86_64 : Utilities for querying DNS name servers
Repo        : appstream
Matched from:
Filename    : /usr/bin/dig
```
Reading it:
- Line 1: **package** `name-[epoch:]version-release.arch : summary`  (this is what you install; use only the **name**, e.g. `htop`).
- `Repo`: where it comes from. `@System` means already installed.
- `Matched from` / `Filename` (or `Provide`): what matched your query.

Capability search:
```
$ dnf provides "pkgconfig(openssl)"
openssl-devel-1:3.2.2-6.el9_5.x86_64 : Files for development of applications which will use OpenSSL
Repo        : appstream
Matched from:
Provide     : pkgconfig(openssl) = 3.2.2
```
Not found:
```
Error: No Matches found
```
(Fix: add the `*/` wildcard prefix or full path, enable CRB/EPEL, or check spelling.)

## 1A.9 `dnf repoquery`
Default (one NEVRA per line, nothing else):
```
$ dnf repoquery nginx
nginx-2:1.24.0-1.el9.x86_64
```
`-l` / `--list` (files in the package):
```
$ dnf repoquery -l nginx
/etc/logrotate.d/nginx
/etc/nginx/nginx.conf
/usr/lib/systemd/system/nginx.service
/usr/sbin/nginx
/usr/share/man/man8/nginx.8.gz
```
`--requires`:
```
$ dnf repoquery --requires nginx
/bin/sh
libc.so.6()(64bit)
libssl.so.3()(64bit)
nginx-core = 2:1.24.0-1.el9
systemd
```
`--whatrequires` (reverse dependencies, returns **packages**):
```
$ dnf repoquery --whatrequires nginx-core
nginx-2:1.24.0-1.el9.x86_64
nginx-mod-http-perl-2:1.24.0-1.el9.x86_64
```
`--provides`:
```
$ dnf repoquery --provides nginx
nginx = 2:1.24.0-1.el9
nginx(x86-64) = 2:1.24.0-1.el9
webserver
```
`--qf` (custom format):
```
$ dnf repoquery --qf "%{name} %{version} %{reponame}" nginx
nginx 1.24.0 appstream
```
`--info` (same layout as `dnf info`), `--location`:
```
$ dnf repoquery --location nginx
https://dl.rockylinux.org/pub/rocky/9/AppStream/x86_64/os/Packages/n/nginx-1.24.0-1.el9.x86_64.rpm
```
`--userinstalled`:
```
$ dnf repoquery --userinstalled | head -3
bash-0:5.1.8-9.el9.x86_64
curl-0:7.76.1-29.el9.x86_64
vim-enhanced-2:8.2.2637-20.el9.x86_64
```
`--deplist` (older/verbose format):
```
$ dnf repoquery --deplist nginx-filesystem
package: nginx-filesystem-2:1.24.0-1.el9.noarch
  dependency: /bin/sh
   provider: bash-5.1.8-9.el9.x86_64
  dependency: nginx-filesystem
   provider: nginx-filesystem-2:1.24.0-1.el9.noarch
```
Nothing found: **empty output** (no error text). Check the exit code and spelling.

## 1A.10 `dnf group` and `dnf module`
```
$ dnf group list
Available Environment Groups:
   Server with GUI
   Server
   Minimal Install
   Workstation
Installed Environment Groups:
   Minimal Install
Available Groups:
   Container Management
   Development Tools
   RPM Development Tools
   Security Tools
   System Tools
```
```
$ dnf group info "Development Tools"
Group: Development Tools
 Description: A basic development environment.
 Mandatory Packages:
   binutils
   glibc-devel
   make
 Default Packages:
   gcc
   gcc-c++
   git
 Optional Packages:
   cmake
   valgrind
```
Package tiers: **Mandatory** (always), **Default** (installed unless excluded), **Optional** (only with `--with-optional`).
```
$ dnf module list nodejs
Rocky Linux 9 - AppStream
Name     Stream   Profiles                                Summary
nodejs   18       common [d], development, minimal, s2i   Javascript runtime
nodejs   20       common [d], development, minimal, s2i   Javascript runtime
nodejs   22       common [d], development, minimal, s2i   Javascript runtime

Hint: [d]efault, [e]nabled, [x]disabled, [i]nstalled
```
Flags next to stream/profile: `[d]` default, `[e]` enabled, `[x]` disabled, `[i]` installed.

## 1A.11 `dnf repolist`
```
$ dnf repolist
repo id        repo name
appstream      Rocky Linux 9 - AppStream
baseos         Rocky Linux 9 - BaseOS
crb            Rocky Linux 9 - CRB
epel           Extra Packages for Enterprise Linux 9 - x86_64
extras         Rocky Linux 9 - Extras
```
`dnf repolist all` adds a third column `status` with `enabled` / `disabled`:
```
repo id    repo name                     status
crb        Rocky Linux 9 - CRB           disabled
epel       Extra Packages for EL 9       enabled
```

## 1A.12 `rpm` queries (installed packages only)
```
$ rpm -q nginx
nginx-1.24.0-1.el9.x86_64
$ rpm -q nonexistent
package nonexistent is not installed
$ rpm -qa | grep -i nginx
nginx-core-1.24.0-1.el9.x86_64
nginx-filesystem-1.24.0-1.el9.noarch
$ rpm -qf /usr/sbin/nginx
nginx-core-1.24.0-1.el9.x86_64
$ rpm -ql nginx-core | head -3
/etc/nginx/fastcgi.conf
/etc/nginx/mime.types
/usr/sbin/nginx
$ rpm -qi nginx-core          # same fields as dnf info (Name, Version, Release, Install Date, ...)
```
`rpm -qf` on an unowned file: `file /path is not owned by any package`.

## 1A.13 `dnf check-update` and exit codes
```
$ dnf check-update
Last metadata expiration check: 0:03:21 ago on Mon 07 Dec 2026 10:15:02 AM EET.

kernel.x86_64                 5.14.0-503.14.1.el9_5      baseos
openssl.x86_64                1:3.2.2-6.el9_5            baseos
$ echo $?
100
```
No updates: empty list and exit code `0`. Error: exit code `1`.

## 1A.14 Reading an install/remove transaction summary
```
$ sudo dnf install htop
Dependencies resolved.
================================================================================
 Package        Architecture     Version               Repository         Size
================================================================================
Installing:
 htop           x86_64           3.3.0-1.el9           epel              180 k

Transaction Summary
================================================================================
Install  1 Package

Total download size: 180 k
Installed size: 450 k
Is this ok [y/N]: y
Downloading Packages:
htop-3.3.0-1.el9.x86_64.rpm                       1.2 MB/s | 180 kB     00:00
--------------------------------------------------------------------------------
Total                                             1.1 MB/s | 180 kB     00:00
Running transaction check
Transaction check succeeded.
Running transaction test
Transaction test succeeded.
Running transaction
  Preparing        :                                                        1/1
  Installing       : htop-3.3.0-1.el9.x86_64                                1/1
  Verifying        : htop-3.3.0-1.el9.x86_64                                1/1

Installed:
  htop-3.3.0-1.el9.x86_64

Complete!
```
Block labels: `Installing`, `Upgrading`, `Removing`, `Installing dependencies`, `Installing weak dependencies`, `Downgrading`, `Reinstalling`. **Always read `Removing:` before pressing `y`.**

## 1A.15 Common "nothing found" messages (quick lookup)

| Command | Message when nothing matches |
|---|---|
| `dnf search X` | `No matches found.` |
| `dnf info X` / `dnf list X` | `Error: No matching Packages to list` |
| `dnf install X` | `No match for argument: X` then `Error: Unable to find a match: X` |
| `dnf provides X` | `Error: No Matches found` |
| `dnf repoquery X` | (empty output) |
| `dnf group info X` | `Error: No group 'X' available.` |
| `dnf module info X` | `Error: No matching Modules to list` |
| `rpm -q X` | `package X is not installed` |
| `rpm -qf FILE` | `file FILE is not owned by any package` |

When a user pastes one of these, go to the troubleshooting playbook (Section 20.1) and suggest the next search method (`search all`, `provides "*/name"`, enable EPEL/CRB, check module streams).

## 1A.16 How Claude should use these samples
- When the user asks "what will it show me?" or "how does the output look?", show the matching sample and explain the columns.
- Label samples as examples; real versions/repos differ.
- If the user pastes real output, **interpret their output**, not the sample.
- Mention dnf5 differences when the user's output looks different (progress bars, "Matched fields:", "Repositories loaded.").

---

# 2. Installing

```bash
sudo dnf install nginx
sudo dnf install nginx php-fpm mariadb-server     # several at once
sudo dnf install -y nginx                          # assume yes (scripts)
sudo dnf install nginx-1.24.0                      # specific version (name-version)
sudo dnf install nginx-1.24.0-1.el9                # name-version-release
sudo dnf install "nginx-*"                         # globs (quote)
sudo dnf install ./package.rpm                     # local file (resolves dependencies)
sudo dnf install https://example.com/pkg.rpm       # remote file
sudo dnf install /usr/bin/htop                     # by file path (dnf finds provider)
sudo dnf install "perl(Data::Dumper)"              # by capability
sudo dnf install --best nginx
sudo dnf install --allowerasing nginx              # allow removing conflicting packages (careful)
sudo dnf install --skip-broken pkgA pkgB           # dnf4: skip unresolvable ones
sudo dnf install --setopt=install_weak_deps=False pkg   # no recommended/weak deps
sudo dnf install --nobest pkg                      # accept older version if latest has dep problems
sudo dnf install --enablerepo=epel htop
sudo dnf install --releasever=9 pkg
sudo dnf reinstall nginx                           # reinstall same version
sudo dnf install --downloadonly nginx              # download without installing
```

Prefer `dnf install ./file.rpm` over `rpm -i file.rpm`, since dnf resolves dependencies.

Install groups:
```bash
sudo dnf group install "Development Tools"
sudo dnf groupinstall "Development Tools"          # dnf4 alias, still works
sudo dnf group install --with-optional "Development Tools"
```

Install a specific module stream:
```bash
sudo dnf module enable nodejs:20
sudo dnf module install nodejs:20/common
```

---

# 3. Removing

```bash
sudo dnf remove nginx
sudo dnf remove nginx php-fpm
sudo dnf autoremove                      # remove orphaned dependencies
sudo dnf autoremove --assumeno           # preview only
sudo dnf group remove "Development Tools"
sudo dnf remove "kernel-core-5.14.0-1*"  # remove old kernel by glob
sudo dnf remove --oldinstallonly         # dnf4: remove old kernels beyond limit
```
Safety rules:
- Read the transaction summary. If it wants to remove `systemd`, `dnf`, `sudo`, `glibc`, `kernel`, `rpm`, or "protected packages", **stop**.
- `dnf` protects essentials via `/etc/dnf/protected.d/*.conf`.
- Never remove the **running** kernel (`uname -r`). dnf refuses by default.
- `dnf remove` also removes packages that **depend** on the target. Review the list.

---

# 4. Updating and upgrading

```bash
dnf check-update                    # list available updates; exit code 100 if updates exist, 0 if none
sudo dnf upgrade                    # upgrade all packages
sudo dnf update                     # alias of upgrade
sudo dnf upgrade nginx              # one package
sudo dnf upgrade --refresh          # force metadata refresh first
sudo dnf upgrade --security         # only security updates
sudo dnf upgrade --bugfix
sudo dnf upgrade --advisory=RHSA-2024:1234
sudo dnf upgrade --exclude=kernel*  # skip kernel
sudo dnf upgrade --best --allowerasing   # last resort for stubborn deps
sudo dnf upgrade-minimal            # smallest version bump that fixes advisories (dnf4)
sudo dnf downgrade nginx            # go to previous version
sudo dnf distro-sync                # sync all packages to repo versions (can downgrade)
```
Note: `dnf update` and `dnf upgrade` are the same in dnf. (Old yum `upgrade` additionally removed obsoleted packages; dnf always handles obsoletes.)

Exit code of `dnf check-update`: **100** = updates available, **0** = none, **1** = error. Remember this in scripts.

## 4.1 Security info (updateinfo)
```bash
dnf updateinfo                          # summary
dnf updateinfo list                     # all advisories
dnf updateinfo list --security
dnf updateinfo list --sec-severity=Critical
dnf updateinfo info RHSA-2024:1234
dnf updateinfo list --cve CVE-2024-1234
dnf updateinfo list --available
dnf updateinfo list --installed
```
On RHEL clones, advisory IDs look like `RHSA-`, `RLSA-` (Rocky), `ALSA-` (Alma), `FEDORA-` on Fedora.

## 4.2 Major version upgrade (offline)
Fedora:
```bash
sudo dnf upgrade --refresh
sudo dnf install dnf-plugin-system-upgrade     # dnf4 only; built-in in dnf5 as `dnf offline`
sudo dnf system-upgrade download --releasever=41
sudo dnf system-upgrade reboot
```
dnf5:
```bash
sudo dnf upgrade --refresh
sudo dnf system-upgrade download --releasever=42
sudo dnf offline reboot
```
RHEL in-place major upgrades use **Leapp** (`leapp preupgrade`, `leapp upgrade`), not `system-upgrade`. Rocky/Alma use ELevate (Leapp-based). Always back up and snapshot first.

---

# 5. Repositories

## 5.1 Listing and inspecting
```bash
dnf repolist                       # enabled repos
dnf repolist all                   # enabled + disabled
dnf repolist --disabled
dnf repolist -v                    # verbose (URLs, metadata expiry)
dnf repoinfo epel                  # details (dnf4: `dnf repoinfo`; dnf5: `dnf repo info`)
```

## 5.2 Enabling / disabling
```bash
sudo dnf config-manager --set-enabled crb              # dnf4 (needs dnf-plugins-core)
sudo dnf config-manager --set-disabled epel
sudo dnf config-manager setopt epel.enabled=0          # dnf5 syntax
sudo dnf install --enablerepo=epel htop                # one-shot
sudo dnf --disablerepo="*" --enablerepo=baseos list available
sudo dnf install --disablerepo=epel pkg
```

## 5.3 Adding repos
```bash
sudo dnf config-manager --add-repo https://example.com/foo.repo     # dnf4
sudo dnf config-manager addrepo --from-repofile=https://example.com/foo.repo   # dnf5
```
Or create a file manually (`/etc/yum.repos.d/myrepo.repo`):
```ini
[myrepo]
name=My Custom Repository
baseurl=https://repo.example.com/el$releasever/$basearch/
# or: metalink=https://... or mirrorlist=https://...
enabled=1
gpgcheck=1
gpgkey=https://repo.example.com/RPM-GPG-KEY-myrepo
repo_gpgcheck=0
module_hotfixes=0
priority=50
skip_if_unavailable=1
```
Variables available in repo files: `$releasever`, `$basearch`, `$arch`, `$contentdir`, `$infra`.

Import a key manually:
```bash
sudo rpm --import https://example.com/RPM-GPG-KEY-example
rpm -qa gpg-pubkey*                                   # list imported keys
rpm -qi gpg-pubkey-xxxxxxxx-yyyyyyyy
```

## 5.4 Well-known repos by distro

**EPEL (Extra Packages for Enterprise Linux)**
```bash
# Rocky / Alma / CentOS Stream
sudo dnf install epel-release
# RHEL 9 (not a clone)
sudo dnf install https://dl.fedoraproject.org/pub/epel/epel-release-latest-9.noarch.rpm
# Also enable CRB (EPEL packages often need it)
sudo dnf config-manager --set-enabled crb            # Rocky/Alma/CentOS Stream 9
sudo crb enable                                       # helper script on EL9 clones
# RHEL: sudo subscription-manager repos --enable codeready-builder-for-rhel-9-$(arch)-rpms
# EL8: PowerTools repo: sudo dnf config-manager --set-enabled powertools   (Rocky/Alma 8: "powertools" or "PowerTools")
```

**RPM Fusion (Fedora; multimedia, NVIDIA, proprietary codecs)**
```bash
sudo dnf install \
  https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm \
  https://mirrors.rpmfusion.org/nonfree/fedora/rpmfusion-nonfree-release-$(rpm -E %fedora).noarch.rpm
```

**COPR (community builds; third-party, use with caution)**
```bash
sudo dnf install dnf-plugins-core        # dnf4
sudo dnf copr enable user/project
sudo dnf copr disable user/project
sudo dnf copr list
```
COPR repos are unvetted. Treat them like random PPAs.

**Other**: Docker CE, Microsoft, Google Chrome, Nginx official, PostgreSQL PGDG, MySQL community, Remi (PHP). Always verify the vendor's official instructions and GPG key fingerprint.

## 5.5 Repo priorities and conflicts
```ini
priority=1     # lower number = higher priority (default 99)
```
Use `exclude=pkg*` inside a repo section to stop a repo from supplying certain packages. Use `includepkgs=` to allow only specific ones.

---

# 6. Groups

```bash
dnf group list                          # (alias: dnf grouplist)
dnf group list --installed
dnf group list --available
dnf group list hidden
dnf group info "Server with GUI"
sudo dnf group install "Development Tools"
sudo dnf group remove "Development Tools"
sudo dnf group upgrade "Development Tools"
sudo dnf group install --with-optional "Virtualization Host"
sudo dnf group mark install "Group Name"
```
Environment groups (e.g. "Minimal Install", "Server", "Workstation") are listed as "Available Environment Groups".

Common useful groups: `Development Tools`, `C Development Tools and Libraries`, `System Tools`, `Network Servers`, `Container Management`, `Virtualization Host`, `Security Tools`, `RPM Development Tools`.

---

# 7. Modules (Modularity) -- RHEL/CentOS/Rocky/Alma 8 and 9, Fedora before it was retired

Modules provide multiple "streams" (versions) of software like Node.js, PHP, PostgreSQL.
```bash
dnf module list
dnf module list php
dnf module info php:8.2
sudo dnf module enable php:8.2
sudo dnf module install php:8.2/common
sudo dnf module reset php
sudo dnf module disable php
sudo dnf module switch-to php:8.3          # change stream
sudo dnf module remove php
```
Common problem: package "not found" or "filtered out by modular filtering". Fix by enabling the right stream or `dnf module reset <name>`.

Note: Fedora retired modularity in Fedora 39+ default repos; RHEL 10 moved away from modules for most content. dnf5 still supports module commands (`dnf module ...`) but module support is limited. Check the distro's docs.

---

# 8. History, undo, rollback

```bash
dnf history                              # list transactions with IDs
dnf history list --reverse
dnf history info 25                      # details of transaction 25
dnf history info last
sudo dnf history undo 25                 # reverse transaction 25 only
sudo dnf history redo 25
sudo dnf history rollback 25             # revert everything AFTER transaction 25 (dangerous)
dnf history userinstalled                # packages user explicitly installed
dnf history list nginx                   # transactions involving nginx
```
Tips:
- `undo` needs the **old package versions still available** in enabled repos or cache. It may fail otherwise.
- `rollback` is heavy-handed. Snapshot (LVM/Btrfs/VM) is safer. On Fedora Btrfs use Snapper; on RHEL consider Boom/LVM snapshots.
- History database lives in `/var/lib/dnf/` (dnf4: `history/` SQLite; dnf5: `/usr/lib/sysimage/libdnf5/`).

---

# 9. Cache and metadata

```bash
sudo dnf makecache                       # build/refresh metadata cache
sudo dnf makecache --timer               # only if expired
sudo dnf clean all                       # remove all cached data
sudo dnf clean metadata
sudo dnf clean packages                  # downloaded rpm files
sudo dnf clean dbcache
sudo dnf clean expire-cache              # mark cache as expired
sudo dnf --refresh upgrade               # one-shot refresh
dnf -C search nginx                      # -C / --cacheonly: use cache only (no network)
```
Cache location: `/var/cache/dnf/` (dnf4) and `/var/cache/libdnf5/` (dnf5).
Keep downloaded packages: set `keepcache=True` in `/etc/dnf/dnf.conf`.

Metadata expiry default: 48 hours (`metadata_expire=48h`). Set `metadata_expire=0` for always-fresh (slower) or `-1` for never expire.

---

# 10. Dependencies and system hygiene

```bash
sudo dnf autoremove                      # remove unneeded deps
dnf repoquery --unneeded                 # (dnf4) list them
dnf repoquery --userinstalled            # what was explicitly installed
sudo dnf mark install pkg                # mark as user-installed (dnf4: dnf mark install)
sudo dnf mark remove pkg                 # mark as dependency (eligible for autoremove)
sudo dnf mark group pkg                  # mark as group-installed
dnf leaves                               # dnf5: leaf packages (nothing depends on them)
sudo dnf check                           # verify rpmdb problems and dependency issues
dnf needs-restarting                     # (dnf-utils/plugin) services using outdated libs
dnf needs-restarting -r                  # does the system need a reboot? exit 1 = reboot needed
dnf needs-restarting -s                  # services needing restart
sudo dnf distro-sync
sudo dnf reinstall pkg
sudo dnf install dnf-utils               # on EL8/9 provides: needs-restarting, repoquery, package-cleanup helpers (dnf4)
```

Find duplicates, orphans, broken:
```bash
sudo dnf repoquery --duplicates
sudo dnf list extras
rpm -Va                                  # verify all installed files (noisy)
rpm -V nginx                             # verify one package
sudo package-cleanup --problems          # needs dnf-utils
sudo package-cleanup --cleandupes        # remove duplicate versions
```

Kernels: control count with `installonly_limit=3` in dnf.conf (default 3; never set below 2).
```bash
rpm -q kernel-core
uname -r
sudo dnf remove --oldinstallonly --setopt installonly_limit=2 kernel
```

---

# 11. Configuration: `/etc/dnf/dnf.conf`

```ini
[main]
gpgcheck=1
installonly_limit=3
clean_requirements_on_remove=True
best=True
skip_if_unavailable=False
# Performance
fastestmirror=True
max_parallel_downloads=10
deltarpm=False
defaultyes=False
# Network
timeout=30
retries=10
minrate=1000
throttle=0
proxy=http://proxy.example.com:3128
proxy_username=user
proxy_password=pass
# Behavior
keepcache=False
install_weak_deps=True
exclude=kernel* nvidia*
metadata_expire=48h
zchunk=True
color=auto
assumeyes=False
```
Key options explained:

| Option | Meaning |
|---|---|
| `gpgcheck` | Verify package signatures (keep **1**) |
| `installonly_limit` | How many kernels (installonly packages) to keep |
| `clean_requirements_on_remove` | Remove unused deps on `dnf remove` |
| `best` | Always try latest version; fail if impossible (set False to fall back) |
| `skip_if_unavailable` | Skip unreachable repos instead of failing |
| `fastestmirror` | Pick fastest mirror (dnf4; slows startup sometimes) |
| `max_parallel_downloads` | Concurrent downloads (default 3, max 20) |
| `defaultyes` | Default answer to prompts becomes Yes |
| `exclude` | Packages never to install/update |
| `install_weak_deps` | Install "Recommends" dependencies |
| `keepcache` | Keep downloaded RPMs |
| `proxy*` | Proxy settings |

Per-run override: `--setopt=key=value` (also `--setopt=repoid.key=value`).
Show effective config:
```bash
dnf config-manager --dump              # dnf4
dnf config-manager --dump-variables
dnf5 config-manager ... / dnf5 --dump-config   # check dnf5 docs
```
Drop-in directories: `/etc/dnf/dnf.conf.d/` (dnf5), `/etc/dnf/protected.d/`, `/etc/dnf/vars/` (custom `$variables`).

---

# 12. Pinning, excluding, version locking

```bash
sudo dnf install python3-dnf-plugin-versionlock       # dnf4; EL: dnf install 'dnf-command(versionlock)'
sudo dnf versionlock add nginx                        # lock currently installed version
sudo dnf versionlock add nginx-1.24.0-1.el9
dnf versionlock list
sudo dnf versionlock delete nginx
sudo dnf versionlock clear
```
Config file: `/etc/dnf/plugins/versionlock.list` (dnf4) or `/etc/dnf/versionlock.toml` (dnf5).

Alternative: `exclude=` in dnf.conf or per repo, or `--exclude=` on the command line.

---

# 13. Downloading, mirroring, local repos

```bash
dnf download nginx                                    # download rpm (dnf-plugins-core)
dnf download --resolve --alldeps nginx                # with all dependencies
dnf download --source nginx                           # source RPM
sudo dnf install --downloadonly --downloaddir=/tmp/rpms nginx
sudo dnf reposync --repoid=baseos --download-metadata -p /srv/mirror    # mirror a repo
sudo dnf reposync --newest-only --repoid=epel -p /srv/mirror
sudo dnf install createrepo_c
createrepo_c /srv/localrepo                           # build repo metadata from RPMs
```
Local repo file:
```ini
[local]
name=Local Repo
baseurl=file:///srv/localrepo
enabled=1
gpgcheck=0   # only acceptable for your own, trusted local files
```
Install from an ISO (air-gapped):
```bash
sudo mount -o loop /path/rhel.iso /mnt/iso
# create /etc/yum.repos.d/iso.repo with baseurl=file:///mnt/iso/BaseOS and AppStream
```

---

# 14. Automatic updates

```bash
sudo dnf install dnf-automatic                        # dnf4; in dnf5: dnf5-plugin-automatic
sudo systemctl enable --now dnf-automatic.timer       # download + apply per config
# alternatives: dnf-automatic-install.timer, dnf-automatic-download.timer, dnf-automatic-notifyonly.timer
```
Config `/etc/dnf/automatic.conf`:
```ini
[commands]
upgrade_type = security      # default | security
download_updates = yes
apply_updates = yes
reboot = never               # never | when-changed | when-needed (dnf5)
[emitters]
emit_via = stdio,email
[email]
email_from = root@example.com
email_to = admin@example.com
```
Check: `systemctl list-timers | grep dnf`, `journalctl -u dnf-automatic`.

---

# 15. Plugins and extras

```bash
sudo dnf install dnf-plugins-core        # config-manager, copr, download, needs-restarting, versionlock, etc.
sudo dnf install dnf-utils               # yum-utils compat
dnf --help | grep -i command
dnf repoquery --installed | grep dnf-plugin
```
Plugin names (dnf4): `config-manager`, `copr`, `download`, `needs-restarting`, `versionlock`, `system-upgrade`, `debuginfo-install`, `builddep`, `changelog`, `repoclosure`, `repodiff`, `repograph`, `reposync`, `leaves`, `playground`, `migrate`.

Useful ones:
```bash
sudo dnf builddep nginx                  # install build dependencies for a package
sudo dnf builddep package.spec
sudo dnf debuginfo-install nginx         # install debuginfo packages
dnf changelog nginx
sudo dnf install dnf-plugin-subscription-manager   # RHEL subscriptions
```

---

# 16. Output control and scripting

| Flag | Meaning |
|---|---|
| `-y`, `--assumeyes` | Answer yes to prompts |
| `--assumeno` | Answer no (dry-run style preview) |
| `-q`, `--quiet` | Less output |
| `-v`, `--verbose` | More output |
| `-C`, `--cacheonly` | Use cache only |
| `--refresh` | Expire metadata first |
| `--setopt=k=v` | Override config for this run |
| `--releasever=N` | Override release version |
| `--installroot=/path` | Operate on another root (chroot/image builds) |
| `--exclude=pkg` | Exclude packages |
| `--enablerepo=ID` / `--disablerepo=ID` | Toggle repos for this run |
| `--best` / `--nobest` | Strictness of version choice |
| `--allowerasing` | Allow removing conflicting packages |
| `--skip-broken` | dnf4: skip unresolvable packages (removed in dnf5 in favor of `--skip-unavailable` and `--no-best`) |
| `--skip-unavailable` | Skip packages that cannot be found |
| `--downloadonly` | Download only |
| `--nogpgcheck` | **Do not use** except in rare controlled cases |
| `--nodocs` | Skip documentation files |
| `--noplugins` | Disable plugins |
| `--color=never` | Disable color |
| `--disableexcludes=all` | Ignore exclude lists |
| `--security`, `--bugfix`, `--enhancement`, `--newpackage` | Advisory filters |

Script-friendly patterns:
```bash
# Is a package installed?
rpm -q nginx >/dev/null 2>&1 && echo yes || echo no
# Install only if missing
rpm -q htop >/dev/null || sudo dnf install -y htop
# Updates available? (exit code 100)
dnf -q check-update; rc=$?
[ $rc -eq 100 ] && echo "updates available"
# Machine-readable list of installed names
rpm -qa --qf '%{NAME}\n' | sort
dnf repoquery --installed --qf '%{name}' | sort -u
# Lock wait (another dnf running)
sudo dnf install -y pkg --setopt=timeout=60
```
Avoid parsing the human output of `dnf list`/`dnf info` in scripts; prefer `rpm -q --qf` or `dnf repoquery --qf`.

Only one dnf process can run at once. If you see "Waiting for process with pid N to finish", wait; do not delete lock files unless you verified no dnf/PackageKit process is running (`ps aux | grep -E 'dnf|packagekit'`).

---

# 17. Containers and image builds

Dockerfile / Containerfile best practices:
```dockerfile
FROM rockylinux:9
RUN dnf -y install --setopt=install_weak_deps=False --nodocs \
        nginx curl \
    && dnf clean all \
    && rm -rf /var/cache/dnf /var/cache/yum
```
- Combine install + clean in **one** `RUN` to keep layers small.
- Use `--setopt=install_weak_deps=False` and `--nodocs` for smaller images.
- On UBI minimal / Fedora minimal images, `microdnf` is used:
  ```bash
  microdnf install -y nginx && microdnf clean all
  microdnf --nodocs --setopt=install_weak_deps=0 install -y pkg
  ```
  microdnf lacks many features (no `history`, limited `repoquery`, no modules in some versions).
- Pin versions when reproducibility matters (`nginx-1.24.0-1.el9`).
- `--installroot` builds a clean root filesystem for custom images:
  ```bash
  sudo dnf --installroot=/mnt/root --releasever=9 install -y @core
  ```

---

# 18. dnf4 vs dnf5 cheat sheet

dnf5 (Fedora 41+) is a C++ rewrite: faster, a single tool, new subcommands. Most daily commands are unchanged.

| Task | dnf4 | dnf5 |
|---|---|---|
| Version | `dnf --version` | `dnf --version` (shows dnf5) |
| Config manager | `dnf config-manager --set-enabled X` | `dnf config-manager setopt X.enabled=1` |
| Add repo | `config-manager --add-repo URL` | `config-manager addrepo --from-repofile=URL` |
| Repo info | `dnf repoinfo` | `dnf repo info` |
| Repo list | `dnf repolist` | `dnf repo list` (and `dnf repolist` still works) |
| Group commands | `dnf group install` | `dnf group install` (same; `groupinstall` removed) |
| History | `dnf history` | `dnf history` (db format different) |
| Offline upgrade | `dnf system-upgrade` | `dnf offline` (`system-upgrade` kept as wrapper) |
| Leaves | plugin / `dnf leaves` | `dnf leaves` |
| Skip broken | `--skip-broken` | `--skip-broken` removed; use `--skip-unavailable`, `--no-best` |
| Autoremove | `dnf autoremove` | `dnf autoremove` |
| Modules | full | limited/legacy |
| Auto updates | `dnf-automatic` | `dnf5 automatic` (plugin) |

Discover dnf5 options: `dnf5 --help`, `dnf5 <command> --help`, `man dnf5`.

---

# 19. yum to dnf translation

| yum | dnf |
|---|---|
| `yum install` | `dnf install` |
| `yum update` | `dnf upgrade` |
| `yum remove` / `erase` | `dnf remove` |
| `yum search` | `dnf search` |
| `yum info` | `dnf info` |
| `yum whatprovides` | `dnf provides` |
| `yum provides */file` | `dnf provides "*/file"` |
| `yum list installed` | `dnf list installed` |
| `yum grouplist` | `dnf group list` |
| `yum groupinstall` | `dnf group install` |
| `yum history` | `dnf history` |
| `yum clean all` | `dnf clean all` |
| `yum repolist` | `dnf repolist` |
| `yum-config-manager` | `dnf config-manager` |
| `yum-utils` | `dnf-utils` / `dnf-plugins-core` |
| `yumdownloader` | `dnf download` |
| `repoquery` | `dnf repoquery` |
| `package-cleanup` | `dnf` subcommands / `dnf-utils` |
| `yum deplist` | `dnf repoquery --deplist` |
| `yum check-update` | `dnf check-update` |
| `yum localinstall x.rpm` | `dnf install ./x.rpm` |
| `yum shell` | not available in dnf4; dnf5 has `dnf shell` |

---

# 20. Troubleshooting playbook

Always read the **first** error line, and run with `-v` or check `/var/log/dnf.log` (dnf4) / `/var/log/dnf5.log` (dnf5) and `/var/log/dnf.rpm.log`.

## 20.1 "No match for argument: pkg"
Cause: not in enabled repos, typo, wrong arch, repo disabled, module filtering.
```bash
dnf search all pkg
dnf provides "*/pkg"
dnf repolist all
dnf list --showduplicates pkg
dnf module list | grep -i pkg
```
Then enable the right repo (EPEL, CRB, RPM Fusion, vendor repo).

## 20.2 "Failed to download metadata for repo 'xxx'" / "Cannot prepare internal mirrorlist"
Common causes: no network/DNS/proxy, dead mirror, EOL distro (CentOS 8 moved to vault; CentOS 7 mirrors gone), wrong `$releasever`, TLS/time problems.
```bash
ping -c2 8.8.8.8 ; curl -I https://mirrors.fedoraproject.org
timedatectl            # wrong clock breaks TLS
sudo dnf clean all && sudo dnf makecache
cat /etc/yum.repos.d/*.repo | grep -E 'baseurl|mirrorlist|metalink'
dnf repolist -v
```
EOL distros: migrate (e.g. CentOS 8 to Rocky/Alma with migrate2rocky / almalinux-deploy) or point repos at vault. Don't leave a system on an EOL release.
Temporary bypass for one broken repo: `--disablerepo=badrepo` or set `skip_if_unavailable=True`.

## 20.3 GPG errors: "GPG check FAILED", "Public key for xxx.rpm is not installed", "signature ... key ID ... NOKEY"
```bash
sudo rpm --import <official-key-URL>
rpm -qa gpg-pubkey*
sudo dnf clean all
```
- Verify the key fingerprint with the vendor's official site.
- If the **key expired/rotated** (common with Docker, Chrome, MySQL, EPEL), re-import the new key and reinstall the release package.
- Avoid `--nogpgcheck`. It disables security for that transaction.

## 20.4 "Error: Problem: package A requires B, but none of the providers can be installed" / conflicting requests
```bash
dnf install pkg --best --allowerasing      # preview and read the removal list carefully
dnf install pkg --nobest
dnf install pkg --skip-broken              # dnf4
dnf repoquery --whatrequires B
dnf repolist ; dnf upgrade --refresh
```
Typical causes: mixing repos (EPEL vs base), module stream mismatch, partial upgrade, wrong `$releasever` repo, third-party repo shipping a conflicting library. Fix the **root cause** (disable/prioritize the repo, align versions with `dnf distro-sync`), not by forcing.

## 20.5 "Error: Transaction test error: file X conflicts between attempted installs of A and B"
Two packages ship the same file. Check `dnf provides /path/file`, then remove one or choose compatible versions. Do not use `rpm --force`.

## 20.6 Lock errors
"Waiting for process with pid X to finish": another dnf/PackageKit/GNOME Software running.
```bash
ps -fp <pid>
sudo systemctl stop packagekit      # if safe
```
"Another app is currently holding the yum lock": same. Stale lock files (`/var/run/dnf.pid`, `/var/cache/dnf/*.pid`) only after confirming no process is running.

## 20.7 RPM database errors ("rpmdb: BDB...", "error: db5 error", "rpmdb checksum is invalid")
```bash
sudo rm -f /var/lib/rpm/__db.*          # EL8 era BDB: remove stale environment files
sudo rpm --rebuilddb
sudo dnf clean all
sudo dnf check
```
Back up `/var/lib/rpm` first. On newer systems (sqlite rpmdb at `/usr/lib/sysimage/rpm`) use `rpm --rebuilddb` as well.

## 20.8 "Not enough free space" / "No space left on device"
```bash
df -h /var /boot /
sudo dnf clean all
sudo dnf autoremove
sudo dnf remove --oldinstallonly       # old kernels
journalctl --vacuum-size=200M
```
`/boot` filling with old kernels is common: lower `installonly_limit`.

## 20.9 Slow dnf
```ini
max_parallel_downloads=10
fastestmirror=True        # dnf4; sometimes slower, test both
deltarpm=False
```
Also: close PackageKit, check mirror/DNS speed, use a local mirror/proxy cache, run `dnf makecache` on a timer.

## 20.10 "Curl error (6/7/28/35/60)"
- (6) Could not resolve host: DNS.
- (7) Failed to connect: firewall/proxy/mirror down.
- (28) Timeout: slow network; raise `timeout`, `retries`.
- (35)/(60) SSL problems: wrong date/time, missing CA certs (`sudo dnf install ca-certificates`, `update-ca-trust`), corporate TLS inspection (add corporate CA to `/etc/pki/ca-trust/source/anchors/` then `update-ca-trust`), or `sslverify` mis-set (do not disable broadly).

## 20.11 "Nothing provides X needed by Y"
Missing dependency in enabled repos. Enable the repo that has X (EPEL/CRB/AppStream/vendor) or install a compatible Y version. Find X with `dnf provides X` and `dnf repoquery --whatprovides X`.

## 20.12 "The following packages are filtered out by modular filtering"
A module stream hides newer packages. `dnf module list`, `dnf module reset <name>`, or enable the intended stream.

## 20.13 Broken after interrupted transaction
```bash
sudo dnf history list
sudo dnf history info last
sudo dnf check
sudo dnf distro-sync
# last resort for half-installed packages: look for duplicates
sudo dnf repoquery --duplicates
sudo package-cleanup --cleandupes       # dnf-utils
sudo dnf reinstall <suspect-packages>
```

## 20.14 Debug checklist
1. `dnf --version`, `cat /etc/os-release`.
2. `dnf repolist -v`; are repos right for this OS version/arch?
3. `sudo dnf clean all && sudo dnf makecache`.
4. Retry with `-v`; read `/var/log/dnf*.log`.
5. Check disk space, time, network, proxy.
6. Look for mixed repos or third-party conflicts.
7. Only then consider `--allowerasing` / `--nobest` after reading what it will do.

---

# 21. RPM companions (when dnf is not enough)

```bash
rpm -q nginx                          # installed? version?
rpm -qa | grep -i nginx               # search installed
rpm -qi nginx                         # info
rpm -ql nginx                         # files in installed package
rpm -qc nginx                         # config files
rpm -qd nginx                         # docs
rpm -qf /usr/sbin/nginx               # which package owns this file
rpm -qR nginx                         # requirements
rpm -q --whatrequires openssl-libs
rpm -qp package.rpm -l                # files in a downloaded rpm
rpm -qpi package.rpm                  # info of a downloaded rpm
rpm -K package.rpm                    # verify signature/digest
rpm -V nginx                          # verify installed files vs db
rpm -q --scripts nginx                # install/uninstall scriptlets
rpm -q --changelog nginx | head
rpm2cpio package.rpm | cpio -idmv     # extract without installing
rpm -q --last | head                  # recently installed packages
rpm -qa --last | head -20
```
`rpm -ivh` / `-Uvh` installs without dependency resolution beyond checking; prefer `dnf install ./file.rpm`.

---

# 22. Recipes (copy and adapt)

**Install a compiler toolchain**
```bash
sudo dnf group install "Development Tools"
sudo dnf install gcc gcc-c++ make cmake kernel-devel kernel-headers
```

**Find and install the package for a missing command**
```bash
cmd=htop; dnf provides "*/bin/$cmd"
sudo dnf install $cmd
```

**Find the -devel package for a pkg-config dependency**
```bash
dnf provides "pkgconfig(libpng)"
sudo dnf install libpng-devel
```

**Install Docker CE on Rocky/Alma/CentOS Stream/RHEL 9**
```bash
sudo dnf install -y dnf-plugins-core
sudo dnf config-manager --add-repo https://download.docker.com/linux/centos/docker-ce.repo
sudo dnf install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
sudo systemctl enable --now docker
```
(On Fedora use the `fedora` repo URL; on dnf5 use `config-manager addrepo --from-repofile=...`.)

**Nginx official repo and install**
```bash
sudo dnf install nginx
sudo systemctl enable --now nginx
sudo firewall-cmd --permanent --add-service={http,https} && sudo firewall-cmd --reload
```

**Safe full update with reboot check**
```bash
sudo dnf upgrade --refresh -y
sudo dnf needs-restarting -r || echo "Reboot required"
```

**Security-only patching**
```bash
sudo dnf updateinfo list --security
sudo dnf upgrade --security -y
```

**Downgrade a bad update**
```bash
dnf list --showduplicates pkg
sudo dnf downgrade pkg-1.2.3-1.el9
sudo dnf versionlock add pkg-1.2.3-1.el9      # prevent re-upgrade until fixed
# or: sudo dnf history undo last
```

**Clean up a fat system**
```bash
sudo dnf autoremove -y
sudo dnf remove --oldinstallonly -y
sudo dnf clean all
```

**List what you installed manually (not dependencies)**
```bash
dnf repoquery --userinstalled
dnf history userinstalled
```

**Reproduce the package set on another machine**
```bash
rpm -qa --qf '%{NAME}\n' | sort -u > packages.txt        # source machine
xargs -a packages.txt sudo dnf install -y                # target (review first!)
```

**Check which repo a package came from**
```bash
dnf info pkg | grep -iE 'repo|repository'
dnf repoquery --installed --qf '%{name} %{from_repo}' pkg
```

**Offline install with all dependencies**
```bash
mkdir /tmp/offline && cd /tmp/offline
dnf download --resolve --alldeps --destdir=. nginx
# copy to the offline host, then:
sudo dnf install ./*.rpm
```

---

# 23. Security and safety principles

- Keep `gpgcheck=1` globally and per repo. Use `repo_gpgcheck=1` where the repo supports it.
- Only add repos from trusted vendors; third-party repos can replace system libraries.
- Use `priority=` and `exclude=` to prevent a third-party repo from overriding base packages.
- Avoid `curl ... | sudo bash` repo setup scripts unless you've read them.
- Don't run `dnf` as root in untrusted contexts; use `sudo`.
- Review every transaction summary before answering `y`, especially "Removing:" sections.
- Snapshot or back up before major upgrades, kernel changes, or `history rollback`.
- Keep the system on supported releases; EOL means no security updates.
- Audit what is installed: `rpm -Va`, `dnf updateinfo list --security`.

---

# 24. Arabic/Egyptian phrase map (for recognizing intent)

| User says | Likely intent | Command direction |
|---|---|---|
| ابحث في الباكيدجات / دور على باكيدج | search | `dnf search all X` |
| الباكيدج ده فيه ايه / معلومات عنه | info | `dnf info X` |
| نزل / ثبت باكيدج | install | `dnf install X` |
| امسح / شيل باكيدج | remove | `dnf remove X` |
| حدّث السيستم | upgrade | `dnf upgrade --refresh` |
| الأمر ده في أنهي باكيدج؟ | provides | `dnf provides "*/cmd"` |
| الريبو / المستودعات | repositories | `dnf repolist`, `config-manager` |
| اللي متثبت عندي | installed | `dnf list installed` |
| ارجع للإصدار القديم | downgrade/undo | `dnf downgrade`, `dnf history undo` |
| امسح الكاش | cache | `dnf clean all` |
| الجروبات | groups | `dnf group list` |
| dnf مش شغال / بيديني ايرور | troubleshooting | Section 20 playbook |

---

# 25. Man pages and official docs

```bash
man dnf            # dnf4
man dnf5
man dnf.conf
man dnf-automatic
man dnf-versionlock
dnf help <command>
dnf <command> --help
```
Online: Fedora Docs (docs.fedoraproject.org), DNF docs (dnf.readthedocs.io for dnf4, dnf5.readthedocs.io for dnf5), Red Hat Customer Portal (RHEL docs), Rocky Linux and AlmaLinux wikis. When unsure about a flag on a specific version, tell the user to confirm with `dnf <command> --help`.

---

# Final checklist before answering

- [ ] Command is correct for the user's dnf version (dnf4 vs dnf5) or the difference is noted.
- [ ] Globs and special characters are quoted.
- [ ] `sudo` used only for state-changing commands.
- [ ] Risky flags carry an explicit warning.
- [ ] Answer language matches the user's language; commands stay in English.
- [ ] A read-only check was offered before any destructive step.
