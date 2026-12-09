//! High-level pacman questions the UI asks. Everything here is blocking and
//! meant to run on a worker thread.

use crate::info::{direct_dep_names, is_meta, is_meta_from_parts, parse_info, parse_size, InfoBlock};
use crate::{localdb, runner};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use tux_abi::text::{is_local_package_file_name, is_valid_package_name};
use tux_abi::{Dependency, DowngradeEntry, MetaMember, Package, PackageDetails, UpdateEntry};

const T_INFO: Duration = Duration::from_secs(10);
const T_PLAN: Duration = Duration::from_secs(20);
const T_SEARCH: Duration = Duration::from_secs(8);
const T_LIST: Duration = Duration::from_secs(15);
const T_CHECK: Duration = Duration::from_secs(60);

/// Cap for search results (the UI paginates them).
pub const SEARCH_LIMIT: usize = 200;

/// Installed package versions, read once per query batch. The local database
/// is plain files, so this is cheaper than one `pacman -Q` process.
fn installed_versions() -> HashMap<String, String> {
    localdb::read_all()
        .into_iter()
        .map(|p| (p.name, p.version))
        .collect()
}

/// Fill the backend-owned update fields for one package: the version found in
/// the local database and whether `version` is strictly newer by pacman's own
/// `vercmp` rules.
fn mark_installed(p: &mut Package, installed: &HashMap<String, String>) {
    match installed.get(&p.name) {
        Some(version) if !version.is_empty() => {
            let newer = p.version != "unknown"
                && !p.version.is_empty()
                && crate::vercmp::vercmp(&p.version, version) == Ordering::Greater;
            p.set_installed_version(version.clone(), newer);
        }
        _ => p.set_installed_version(String::new(), false),
    }
}

fn package_from_block(b: &InfoBlock) -> Option<Package> {
    Some(Package {
        name: b.get("Name")?.clone(),
        repo: b.get("Repository").cloned().unwrap_or_default(),
        version: b.get("Version").cloned().unwrap_or_default(),
        description: b.get("Description").cloned().unwrap_or_default(),
        installed: false,
        ..Default::default()
    })
}

/// Package that pacman does not know in its sync databases.
fn fallback_package(name: &str) -> Package {
    if let Some(lp) = localdb::read_one(name) {
        return Package {
            name: lp.name,
            repo: "aur".into(),
            version: lp.version,
            description: lp.description,
            installed: true,
            ..Default::default()
        };
    }
    Package {
        name: name.to_string(),
        repo: "aur".into(),
        version: "unknown".into(),
        description: "Not found in the synced repositories (probably an AUR package).".into(),
        installed: false,
        ..Default::default()
    }
}

/// Look up many packages with a single `pacman -Si` call. The result has
/// exactly one entry per requested name, in order.
pub fn packages_by_name(names: &[String]) -> Vec<Package> {
    let valid: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| is_valid_package_name(n))
        .collect();
    let installed = installed_versions();

    let mut found: HashMap<String, Package> = HashMap::new();
    if !valid.is_empty() {
        let mut args: Vec<&str> = vec!["-Si", "--"];
        args.extend(valid.iter().copied());
        let out = runner::run_pacman(&args, T_INFO);
        for block in parse_info(&out.stdout) {
            if let Some(p) = package_from_block(&block) {
                found.insert(p.name.clone(), p);
            }
        }
    }

    names
        .iter()
        .map(|n| {
            let mut p = found
                .remove(n.as_str())
                .unwrap_or_else(|| fallback_package(n));
            p.installed = installed.contains_key(n.as_str());
            mark_installed(&mut p, &installed);
            p
        })
        .collect()
}

pub fn exact(name: &str) -> Package {
    packages_by_name(&[name.to_string()])
        .pop()
        .unwrap_or_default()
}

/// Read-only metadata of a local `.pkg.tar.*` file (`pacman -Qip`). Returns
/// `(package, details, reinstall)`; `reinstall` means the same version is
/// already in the local database. Nothing is installed here.
pub fn local_package(path: &str) -> Result<(Package, PackageDetails, bool), String> {
    let file = Path::new(path);
    let file_name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if !file.is_absolute() || !file.is_file() || !is_local_package_file_name(file_name) {
        return Err("Not an existing local package file (.pkg.tar.zst/xz/gz/bz2)".into());
    }
    let out = runner::run_pacman(&["-Qip", "--", path], T_INFO);
    if !out.success() {
        let why = if out.timed_out {
            "pacman timed out".to_string()
        } else {
            first_line(&out.stderr)
        };
        return Err(format!("Cannot read the package file: {why}"));
    }
    let block = parse_info(&out.stdout)
        .into_iter()
        .next()
        .ok_or_else(|| "pacman returned no package information".to_string())?;
    let name = block.get("Name").cloned().unwrap_or_default();
    if !is_valid_package_name(&name) {
        return Err("pacman did not report a valid package name".into());
    }
    let version = block.get("Version").cloned().unwrap_or_default();
    let app_size = block
        .get("Installed Size")
        .map(|s| parse_size(s))
        .unwrap_or(0);
    let local = localdb::read_one(&name);
    let reinstall = local.as_ref().is_some_and(|l| l.version == version);
    let installed_version = local.as_ref().map(|l| l.version.clone()).unwrap_or_default();
    let mut package = Package {
        name,
        repo: "local".into(),
        version,
        description: block.get("Description").cloned().unwrap_or_default(),
        installed: local.is_some(),
        ..Default::default()
    };
    package.set_installed_version(installed_version, false);
    let details = PackageDetails {
        app_size,
        total_installed: app_size,
        plan_ok: false,
        ..Default::default()
    };
    Ok((package, details, reinstall))
}

fn normalize(s: &str) -> String {
    tux_abi::text::normalize_arabic(s)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `pacman -Ss` arguments are POSIX regexes: escape what the user typed.
pub fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        if "\\.^$*+?()[]{}|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Search the sync databases. Results are filtered to names that contain the
/// normalized query (ignoring case, spaces, `-`, `_`, `.`) and ranked: exact
/// match, then prefix, then shorter names first.
pub fn search(query: &str, limit: usize) -> Vec<Package> {
    let words: Vec<String> = query.split_whitespace().map(regex_escape).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut args: Vec<&str> = vec!["-Ss", "--"];
    args.extend(words.iter().map(String::as_str));
    let out = runner::run_pacman(&args, T_SEARCH);
    parse_search(&out.stdout, query, limit, &installed_versions())
}

fn parse_search(
    text: &str,
    query: &str,
    limit: usize,
    installed: &HashMap<String, String>,
) -> Vec<Package> {
    let nq = normalize(query);
    // `pacman -Ss` already searched descriptions, but this parser keeps only
    // names containing the query. For Arabic queries, accept a normalized
    // description match too, so `احمد` finds a package described as `أحمد`.
    let arabic = tux_abi::text::contains_arabic(query);
    let mut found: Vec<(u8, Package)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut current: Option<Package> = None;

    let mut flush = |p: Option<Package>, found: &mut Vec<(u8, Package)>| {
        let Some(mut p) = p else { return };
        let nn = normalize(&p.name);
        let name_match = nn.contains(&nq);
        let description_match = arabic && normalize(&p.description).contains(&nq);
        if (!name_match && !description_match) || !seen.insert(p.name.clone()) {
            return;
        }
        p.installed = installed.contains_key(&p.name);
        mark_installed(&mut p, installed);
        let rank = if nn == nq {
            0
        } else if nn.starts_with(&nq) {
            1
        } else {
            2
        };
        found.push((rank, p));
    };

    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            flush(current.take(), &mut found);
            let mut parts = line.split_whitespace();
            if let (Some(head), Some(version)) = (parts.next(), parts.next()) {
                if let Some((repo, name)) = head.split_once('/') {
                    current = Some(Package {
                        name: name.to_string(),
                        repo: repo.to_string(),
                        version: version.to_string(),
                        description: String::new(),
                        installed: false,
                        ..Default::default()
                    });
                }
            }
        } else if let Some(p) = current.as_mut() {
            p.description = line.trim().to_string();
        }
    }
    flush(current.take(), &mut found);

    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.name.len().cmp(&b.1.name.len()))
            .then(a.1.name.cmp(&b.1.name))
    });
    found.into_iter().take(limit).map(|(_, p)| p).collect()
}

fn parse_plan(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|l| {
            let (name, size) = l.split_once('|')?;
            let name = name.trim();
            if name.is_empty() || name.contains(' ') {
                return None;
            }
            Some((name.to_string(), size.trim().parse().unwrap_or(0)))
        })
        .collect()
}

/// One batched `pacman -Sp` for a list of targets (no process per package).
fn plan_for(targets: &[String]) -> Vec<(String, u64)> {
    if targets.is_empty() {
        return Vec::new();
    }
    let mut args: Vec<&str> = vec!["-Sp", "--print-format", "%n|%s", "--"];
    args.extend(targets.iter().map(String::as_str));
    parse_plan(&runner::run_pacman(&args, T_PLAN).stdout)
}

/// One batched `pacman -Si` for a list of names.
fn info_for(names: &[String]) -> Vec<InfoBlock> {
    if names.is_empty() {
        return Vec::new();
    }
    let mut args: Vec<&str> = vec!["-Si", "--"];
    args.extend(names.iter().map(String::as_str));
    parse_info(&runner::run_pacman(&args, T_PLAN).stdout)
}

/// Ask pacman's own resolver what installing `name` would do.
///
/// Normal packages take the original path: one `-Sp`, then one `-Si` for the
/// planned packages. A meta package additionally gets one `-Si` for its direct
/// dependencies so the page can show its first-level members; all of them are
/// still fetched in a single batch.
pub fn details(name: &str) -> PackageDetails {
    let mut d = PackageDetails::default();
    if !is_valid_package_name(name) {
        return d;
    }
    let installed = localdb::installed_names();
    let mut planned = plan_for(&[name.to_string()]);

    // Determine the meta flag without an extra process for ordinary packages:
    // the target is part of the plan when it is not installed, and the local
    // database already holds depends/size when it is.
    let (is_meta, member_names) = if planned.is_empty() {
        match localdb::read_one(name) {
            Some(lp) => (is_meta_from_parts(lp.install_size, &lp.depends.join(" ")), lp.depends.clone()),
            None => {
                // Plan failed (conflicts / uninstallable meta): still read the
                // sync info so the page can explain what the package contains.
                let blocks = info_for(&[name.to_string()]);
                match blocks.first() {
                    Some(b) => (
                        is_meta(b),
                        direct_dep_names(b.get("Depends On").map(String::as_str).unwrap_or("")),
                    ),
                    None => (false, Vec::new()),
                }
            }
        }
    } else {
        let blocks = info_for(&planned.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>());
        match blocks.iter().find(|b| b.get("Name").map(String::as_str) == Some(name)) {
            Some(b) => (
                is_meta(b),
                direct_dep_names(b.get("Depends On").map(String::as_str).unwrap_or("")),
            ),
            None => (false, Vec::new()),
        }
    };
    d.is_meta = is_meta;

    if !is_meta && planned.is_empty() {
        // Foreign / AUR / unresolvable / ordinary installed package.
        if let Some(lp) = localdb::read_one(name) {
            d.app_size = lp.install_size;
            d.total_installed = lp.install_size;
        }
        return d;
    }

    // An installed meta package has an empty plan for itself; resolve its
    // missing members instead (one more batched -Sp, only on meta pages).
    if is_meta && planned.is_empty() {
        planned = plan_for(&member_names);
    }
    let planned_names: Vec<String> = planned.iter().map(|(n, _)| n.clone()).collect();
    let blocks = info_for(&planned_names);
    let sizes: HashMap<String, u64> = blocks
        .iter()
        .filter_map(|b| Some((b.get("Name")?.clone(), parse_size(b.get("Installed Size")?))))
        .collect();
    let download_of: HashMap<String, u64> = planned.iter().cloned().collect();

    if is_meta {
        let member_blocks = info_for(&member_names);
        let mut members: Vec<MetaMember> = member_blocks
            .iter()
            .filter_map(|b| {
                let name = b.get("Name")?.clone();
                let already = installed.contains(&name);
                let download = download_of.get(&name).copied().unwrap_or(0);
                Some(MetaMember {
                    name: name.clone(),
                    repo: b.get("Repository").cloned().unwrap_or_default(),
                    version: b.get("Version").cloned().unwrap_or_default(),
                    description: b.get("Description").cloned().unwrap_or_default(),
                    installed: already,
                    installed_size: parse_size(b.get("Installed Size").map(String::as_str).unwrap_or("")),
                    download_size: download,
                    will_install: !already && download_of.contains_key(&name),
                })
            })
            .collect();
        members.sort_by(|a, b| {
            b.installed.cmp(&a.installed).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        d.members = members;
    }

    let mut deps: Vec<Dependency> = Vec::new();
    for (n, download) in &planned {
        let isz = sizes.get(n).copied().unwrap_or(0);
        let already = installed.contains(n);
        d.total_installed += isz;
        if !already {
            d.total_download += *download;
            d.net_upgrade += isz;
        }
        if n == name {
            d.app_size = isz;
            continue;
        }
        if already {
            d.installed_deps += isz;
        } else {
            d.new_deps += isz;
        }
        deps.push(Dependency { name: n.clone(), size_bytes: isz, installed: already });
    }
    if d.app_size == 0 {
        if let Some(lp) = localdb::read_one(name) {
            d.app_size = lp.install_size;
        }
    }
    deps.sort_by_key(|x| !x.installed); // stable: installed first
    d.dependencies = deps;
    d.plan_ok = true;
    d
}

/// `pacman -Sl` → package name → `(repo, version)`. The first repository that
/// carries a name wins, exactly like `pacman -Si` / install resolution.
fn parse_sync_versions(text: &str) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(repo), Some(name), Some(version)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        map.entry(name.to_string())
            .or_insert_with(|| (repo.to_string(), version.to_string()));
    }
    map
}

/// Version of every package in the sync databases, with its repository.
/// One `pacman -Sl` process; used by the downgrade detector.
pub fn sync_versions() -> Result<HashMap<String, (String, String)>, String> {
    let out = runner::run_pacman(&["-Sl"], T_LIST);
    if out.timed_out {
        return Err("Timed out while reading the repository databases".into());
    }
    if out.code != Some(0) && out.stdout.is_empty() {
        return Err(format!(
            "Cannot read the repository databases: {}",
            first_line(&out.stderr)
        ));
    }
    Ok(parse_sync_versions(&out.stdout))
}

/// Installed packages newer than their repository version, using `pacman -Sl`
/// and the local database with `crate::vercmp`.
pub fn downgrades() -> Result<Vec<DowngradeEntry>, String> {
    let repos = sync_versions()?;
    let mut entries: Vec<DowngradeEntry> = localdb::read_all()
        .into_iter()
        .filter_map(|local| {
            let (repo, repo_version) = repos.get(&local.name)?;
            if crate::vercmp::vercmp(local.version.as_str(), repo_version.as_str())
                != std::cmp::Ordering::Greater
            {
                return None;
            }
            Some(DowngradeEntry {
                name: local.name,
                repo: repo.clone(),
                local_version: local.version,
                repo_version: repo_version.clone(),
            })
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// Explicitly installed packages, read straight from the local database.
pub fn installed_packages() -> Vec<Package> {
    let repos = sync_versions().unwrap_or_default();
    let mut list: Vec<Package> = localdb::read_all()
        .into_iter()
        .filter(|p| p.explicit)
        .map(|p| {
            let installed_version = p.version;
            let repo = repos
                .get(&p.name)
                .map(|(r, _)| r.clone())
                .unwrap_or_else(|| "aur".into());
            let newer = repos.get(&p.name).is_some_and(|(_, repo_version)| {
                crate::vercmp::vercmp(repo_version, &installed_version) == Ordering::Greater
            });
            let mut pkg = Package {
                repo,
                name: p.name,
                version: installed_version.clone(),
                description: p.description,
                installed: true,
                ..Default::default()
            };
            pkg.set_installed_version(installed_version, newer);
            pkg
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

fn parse_updates(text: &str) -> Vec<UpdateEntry> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (name, old, arrow, new) = (it.next()?, it.next()?, it.next()?, it.next()?);
            (arrow == "->").then(|| UpdateEntry {
                name: name.to_string(),
                old_version: old.to_string(),
                new_version: new.to_string(),
            })
        })
        .collect()
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("unknown error").trim().to_string()
}

/// Pending upgrades. Prefers `checkupdates` (pacman-contrib): it syncs a
/// private copy of the databases, needs no root and cannot cause a partial
/// upgrade. Falls back to `pacman -Qu` (whatever was last synced).
pub fn updates() -> Result<Vec<UpdateEntry>, String> {
    let use_contrib = runner::in_path("checkupdates");
    let out = if use_contrib {
        runner::run("checkupdates", &[], T_CHECK)
    } else {
        runner::run_pacman(&["-Qu"], T_INFO)
    };

    let entries = parse_updates(&out.stdout);
    if !entries.is_empty() {
        return Ok(entries);
    }
    if out.timed_out {
        return Err("Timed out while checking for updates".into());
    }
    match (use_contrib, out.code) {
        (true, Some(0 | 2)) | (false, Some(0 | 1)) => Ok(entries),
        _ => Err(format!("Update check failed: {}", first_line(&out.stderr))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape() {
        assert_eq!(regex_escape("c++"), "c\\+\\+");
        assert_eq!(regex_escape("a.b"), "a\\.b");
    }

    #[test]
    fn search_ranking() {
        let text = "extra/vlc-plugin-x 1.0-1\n    plugin\nextra/vlc 3.0-1 (vlc-plugins)\n    The player\nextra/libvlc 3.0-1\n    lib\n";
        let r = parse_search(text, "vlc", 10, &HashMap::new());
        let names: Vec<_> = r.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["vlc", "vlc-plugin-x", "libvlc"]);
        assert_eq!(r[0].description, "The player");
    }

    #[test]
    fn search_marks_only_a_strictly_newer_repository_version() {
        let text = "extra/vlc 3.0-1\n    The player\nextra/libvlc 3.0-1\n    lib\n";
        let installed = HashMap::from([
            ("vlc".to_string(), "3.0-0".to_string()),
            ("libvlc".to_string(), "3.0-1".to_string()),
        ]);
        let r = parse_search(text, "vlc", 10, &installed);
        let vlc = r.iter().find(|p| p.name == "vlc").unwrap();
        assert_eq!(vlc.installed_version, "3.0-0");
        assert!(vlc.update_available);
        let lib = r.iter().find(|p| p.name == "libvlc").unwrap();
        // Equal versions are not an update.
        assert_eq!(lib.installed_version, "3.0-1");
        assert!(!lib.update_available);
    }

    #[test]
    fn sync_versions_parse_keeps_first_repository() {
        let map = parse_sync_versions(
            "core foo 1.0-1\nextra foo 2.0-1\nextra bar 3.0-2 [installed]\n",
        );
        assert_eq!(map.get("foo"), Some(&("core".to_string(), "1.0-1".to_string())));
        assert_eq!(map.get("bar"), Some(&("extra".to_string(), "3.0-2".to_string())));
    }

    #[test]
    fn updates_parse() {
        let u = parse_updates("linux 6.1-1 -> 6.2-1\nbad line\n");
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].new_version, "6.2-1");
    }

    #[test]
    fn plan_parse() {
        let p = parse_plan("foo|123\nwarning: x y|1\nbar|abc\n");
        assert_eq!(p, vec![("foo".to_string(), 123), ("bar".to_string(), 0)]);
    }
}
