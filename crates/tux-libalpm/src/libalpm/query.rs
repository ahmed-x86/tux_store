//! Read-only questions answered straight from libalpm's local and sync
//! databases.

use super::{answer_question, open};
use alpm::{Alpm, Package as AlpmPackage, TransFlag};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use tux_pacman::info::{direct_dep_names, is_meta_from_parts};
use tux_abi::text::is_valid_package_name;
use tux_abi::{Dependency, DowngradeEntry, MetaMember, Package, PackageDetails, UpdateEntry};

fn normalize(s: &str) -> String {
    tux_abi::text::normalize_arabic(s)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `alpm_db_search` takes POSIX regexes: escape what the user typed.
fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        if "\\.^$*+?()[]{}|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn installed_versions(handle: &Alpm) -> HashMap<String, String> {
    handle
        .localdb()
        .pkgs()
        .iter()
        .map(|p| (p.name().to_string(), p.version().to_string()))
        .collect()
}

fn repo_of(pkg: &alpm::Pkg) -> String {
    pkg.db().map(|db| db.name().to_string()).unwrap_or_default()
}

/// Build a package row; `installed_version` is `Some` only when the local
/// database has the name. libalpm's own `vercmp` decides whether the sync
/// version is a real upgrade.
fn package_of(pkg: &alpm::Pkg, installed_version: Option<&str>) -> Package {
    let mut p = Package {
        name: pkg.name().to_string(),
        repo: repo_of(pkg),
        version: pkg.version().to_string(),
        description: pkg.desc().unwrap_or_default().to_string(),
        installed: installed_version.is_some(),
        ..Default::default()
    };
    match installed_version {
        Some(local) => {
            let newer =
                alpm::vercmp(pkg.version().as_str(), local) == std::cmp::Ordering::Greater;
            p.set_installed_version(local.to_string(), newer);
        }
        None => p.set_installed_version(String::new(), false),
    }
    p
}

fn fallback_package(handle: &Alpm, name: &str) -> Package {
    if let Ok(lp) = handle.localdb().pkg(name) {
        let mut p = Package {
            name: lp.name().to_string(),
            repo: "aur".into(),
            version: lp.version().to_string(),
            description: lp.desc().unwrap_or_default().to_string(),
            installed: true,
            ..Default::default()
        };
        p.set_installed_version(lp.version().to_string(), false);
        return p;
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

/// Search every sync database. The ranking is the same as the direct engine:
/// exact normalized match first, then prefix, then the rest; shorter names win
/// ties.
pub fn search(query: &str, limit: usize) -> Vec<Package> {
    let words: Vec<String> = query.split_whitespace().map(regex_escape).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let handle = match open() {
        Ok(h) => h,
        Err(e) => {
            log::warn!("{e}");
            return Vec::new();
        }
    };
    let installed = installed_versions(&handle);
    let nq = normalize(query);
    let arabic = tux_abi::text::contains_arabic(query);
    let mut found: Vec<(u8, Package)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for db in handle.syncdbs().iter() {
        let packages = match db.search(words.iter().map(String::as_str)) {
            Ok(list) => list,
            Err(e) => {
                log::warn!("libalpm: cannot search {}: {e}", db.name());
                continue;
            }
        };
        for pkg in packages.iter() {
            let name = pkg.name().to_string();
            let nn = normalize(&name);
            let description = pkg.desc().unwrap_or_default();
            let name_match = nn.contains(&nq);
            let description_match = arabic && normalize(description).contains(&nq);
            if (!name_match && !description_match) || !seen.insert(name.clone()) {
                continue;
            }
            let p = package_of(pkg, installed.get(&name).map(String::as_str));
            let rank = if nn == nq {
                0
            } else if nn.starts_with(&nq) {
                1
            } else {
                2
            };
            found.push((rank, p));
        }
    }

    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.name.len().cmp(&b.1.name.len()))
            .then(a.1.name.cmp(&b.1.name))
    });
    found.into_iter().take(limit).map(|(_, p)| p).collect()
}

/// One entry per requested name, in the same order.
pub fn packages_by_name(names: &[String]) -> Vec<Package> {
    let handle = match open() {
        Ok(h) => h,
        Err(e) => {
            log::warn!("{e}");
            return names
                .iter()
                .map(|n| Package {
                    name: n.clone(),
                    repo: "aur".into(),
                    version: "unknown".into(),
                    description: "libalpm is unavailable.".into(),
                    ..Default::default()
                })
                .collect();
        }
    };
    let installed = installed_versions(&handle);

    names
        .iter()
        .map(|name| {
            if is_valid_package_name(name) {
                for db in handle.syncdbs().iter() {
                    if let Ok(pkg) = db.pkg(name.as_str()) {
                        return package_of(pkg, installed.get(name).map(String::as_str));
                    }
                }
            }
            fallback_package(&handle, name)
        })
        .collect()
}

pub fn exact(name: &str) -> Package {
    packages_by_name(&[name.to_string()])
        .pop()
        .unwrap_or_default()
}

fn sync_package<'a>(handle: &'a Alpm, name: &str) -> Option<&'a AlpmPackage> {
    handle
        .syncdbs()
        .iter()
        .find_map(|db| db.pkg(name).ok())
}

fn question_callback(handle: &Alpm) {
    handle.set_question_cb((), |mut q, _| answer_question(&mut q));
}

/// Ask libalpm's own resolver what installing `name` would do.
///
/// The meta-package rule is shared with `tux-pacman`: zero installed size plus
/// a non-empty direct `Depends On`. For a meta package the plan is resolved
/// from its members in one transaction, so both engines answer the same thing.
pub fn details(name: &str) -> PackageDetails {
    let mut d = PackageDetails::default();
    if !is_valid_package_name(name) {
        return d;
    }
    let mut handle = match open() {
        Ok(h) => h,
        Err(e) => {
            log::warn!("{e}");
            return d;
        }
    };

    // Copy everything we need out of the handle before starting a transaction
    // (which needs a mutable borrow).
    let (is_meta, member_names, target_isize, target_found) = if let Some(t) = sync_package(&handle, name) {
        let deps: Vec<String> = t.depends().iter().map(|x| x.to_string()).collect();
        let isize = t.isize().max(0) as u64;
        (is_meta_from_parts(isize, &deps.join(" ")), direct_dep_names(&deps.join(" ")), isize, true)
    } else if let Ok(lp) = handle.localdb().pkg(name) {
        let deps: Vec<String> = lp.depends().iter().map(|x| x.to_string()).collect();
        let isize = lp.isize().max(0) as u64;
        (is_meta_from_parts(isize, &deps.join(" ")), direct_dep_names(&deps.join(" ")), isize, false)
    } else {
        (false, Vec::new(), 0, false)
    };
    d.is_meta = is_meta;

    if !is_meta && !target_found {
        // Foreign / AUR / unknown: show at least what is on disk.
        if let Ok(lp) = handle.localdb().pkg(name) {
            d.app_size = lp.isize().max(0) as u64;
            d.total_installed = d.app_size;
        }
        return d;
    }

    question_callback(&handle);
    let targets: Vec<&str> = if is_meta && !member_names.is_empty() {
        member_names.iter().map(String::as_str).collect()
    } else {
        vec![name]
    };
    let planned = match prepare_install_many(&mut handle, &targets) {
        Ok(list) => list,
        Err(e) => {
            log::warn!("libalpm: no plan for {name}: {e}");
            d.app_size = target_isize;
            d.total_installed = d.app_size;
            return d;
        }
    };
    let installed = installed_versions(&handle);
    let download_of: HashMap<String, u64> = planned.iter().map(|e| (e.name.clone(), e.download_size)).collect();

    if is_meta {
        let mut members: Vec<MetaMember> = member_names
            .iter()
            .filter_map(|m| {
                let pkg = sync_package(&handle, m)?;
                let already = installed.contains_key(m);
                let download = download_of.get(m).copied().unwrap_or(0);
                Some(MetaMember {
                    name: m.clone(),
                    repo: repo_of(pkg),
                    version: pkg.version().to_string(),
                    description: pkg.desc().unwrap_or_default().to_string(),
                    installed: already,
                    installed_size: pkg.isize().max(0) as u64,
                    download_size: download,
                    will_install: !already && download_of.contains_key(m),
                })
            })
            .collect();
        members.sort_by(|a, b| {
            b.installed.cmp(&a.installed).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        d.members = members;
    }

    let mut deps: Vec<Dependency> = Vec::new();
    for entry in planned {
        let isz = entry.install_size;
        let already = installed.contains_key(&entry.name);
        d.total_installed += isz;
        if !already {
            d.total_download += entry.download_size;
            d.net_upgrade += isz;
        }
        if entry.name == name {
            d.app_size = isz;
            continue;
        }
        if already {
            d.installed_deps += isz;
        } else {
            d.new_deps += isz;
        }
        deps.push(Dependency {
            name: entry.name,
            size_bytes: isz,
            installed: already,
        });
    }
    if d.app_size == 0 {
        if let Ok(lp) = handle.localdb().pkg(name) {
            d.app_size = lp.isize().max(0) as u64;
        }
    }
    deps.sort_by_key(|x| !x.installed); // stable: installed first
    d.dependencies = deps;
    d.plan_ok = true;
    d
}

struct PlanEntry {
    name: String,
    download_size: u64,
    install_size: u64,
}

/// Run one transaction up to `trans_prepare` for all targets and return the
/// packages it would add. The transaction is released before returning.
fn prepare_install_many(handle: &mut Alpm, names: &[&str]) -> Result<Vec<PlanEntry>, String> {
    let mut targets = Vec::new();
    for name in names {
        targets.push(
            handle
                .syncdbs()
                .iter()
                .find_map(|db| db.pkg(*name).ok())
                .ok_or_else(|| format!("package not found: {name}"))?,
        );
    }
    handle
        .trans_init(TransFlag::NO_LOCK)
        .map_err(|e| format!("transaction init failed: {e}"))?;
    for (name, target) in names.iter().zip(targets) {
        handle
            .trans_add_pkg(target)
            .map_err(|e| format!("cannot add {name} to the transaction: {e}"))?;
    }
    let result = prepare_plan(handle);
    let _ = handle.trans_release();
    result
}

fn prepare_plan(handle: &mut Alpm) -> Result<Vec<PlanEntry>, String> {
    if let Err(e) = handle.trans_prepare() {
        return Err(super::describe_prepare_error(&e));
    }

    Ok(handle
        .trans_add()
        .iter()
        .map(|pkg| PlanEntry {
            name: pkg.name().to_string(),
            download_size: pkg.download_size().max(0) as u64,
            install_size: pkg.isize().max(0) as u64,
        })
        .collect())
}

/// Explicitly installed packages, labelled with the repository that still
/// carries them (if any).
pub fn installed_packages() -> Vec<Package> {
    let handle = match open() {
        Ok(h) => h,
        Err(e) => {
            log::warn!("{e}");
            return Vec::new();
        }
    };

    let mut repos: HashMap<String, (String, String)> = HashMap::new();
    for db in handle.syncdbs().iter() {
        for pkg in db.pkgs().iter() {
            repos
                .entry(pkg.name().to_string())
                .or_insert_with(|| (db.name().to_string(), pkg.version().to_string()));
        }
    }

    let mut list: Vec<Package> = handle
        .localdb()
        .pkgs()
        .iter()
        .filter(|p| p.reason() == alpm::PackageReason::Explicit)
        .map(|p| {
            let installed_version = p.version().to_string();
            let newer = repos.get(p.name()).is_some_and(|(_, repo_version)| {
                alpm::vercmp(repo_version.as_str(), installed_version.as_str())
                    == Ordering::Greater
            });
            let mut pkg = Package {
                name: p.name().to_string(),
                repo: repos
                    .get(p.name())
                    .map(|(repo, _)| repo.clone())
                    .unwrap_or_else(|| "aur".into()),
                version: installed_version.clone(),
                description: p.desc().unwrap_or_default().to_string(),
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

/// Pending upgrades, computed from the sync databases that were last updated
/// (the direct engine prefers `checkupdates`, which does its own private sync;
/// this path never touches the network).
pub fn updates() -> Result<Vec<UpdateEntry>, String> {
    let handle = open()?;
    let mut entries: Vec<UpdateEntry> = handle
        .localdb()
        .pkgs()
        .iter()
        .filter_map(|local| {
            let new = local.sync_new_version(handle.syncdbs())?;
            Some(UpdateEntry {
                name: local.name().to_string(),
                old_version: local.version().to_string(),
                new_version: new.version().to_string(),
            })
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// Installed packages whose local version is **newer** than the version in
/// their sync repository. These are the packages a normal `-Syu` keeps (with
/// a warning) and `-Syuu` would replace.
pub fn downgrades() -> Result<Vec<DowngradeEntry>, String> {
    let handle = open()?;
    let mut entries: Vec<DowngradeEntry> = handle
        .localdb()
        .pkgs()
        .iter()
        .filter_map(|local| {
            let sync = sync_package(&handle, local.name())?;
            if alpm::vercmp(local.version().as_str(), sync.version().as_str())
                != Ordering::Greater
            {
                return None;
            }
            Some(DowngradeEntry {
                name: local.name().to_string(),
                repo: repo_of(sync),
                local_version: local.version().to_string(),
                repo_version: sync.version().to_string(),
            })
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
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
    fn normalization() {
        assert_eq!(normalize("Foo-Bar_baz.qux"), "foobarbazqux");
    }
}
