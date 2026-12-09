//! Read-only questions answered with apt/dpkg tools. Every external command
//! goes through `runner::run` with the same budgets as tux-pacman.

use crate::info::{download_size, installed_size_kib, is_meta, parse_stanzas};
use crate::runner::{run, Captured, T_CHECK, T_INFO, T_PLAN, T_SEARCH};
use tux_abi::text::is_valid_package_name;
use tux_abi::{Dependency, MetaMember, Package, PackageDetails, UpdateEntry};

const SEARCH_LIMIT: usize = 200;

fn normalize(s: &str) -> String {
    tux_abi::text::normalize_arabic(s)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// One `apt-cache show --no-all-versions` for all names.
pub fn packages_by_name(names: &[String]) -> Vec<Package> {
    let valid: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| is_valid_package_name(n))
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }
    let mut args: Vec<&str> = vec!["apt-cache", "show", "--no-all-versions"];
    args.extend(valid);
    let out = run("apt-cache", &args[1..], T_INFO);
    let found: Vec<(String, Package)> = parse_stanzas(&out.stdout)
        .into_iter()
        .filter_map(|f| {
            let name = f.get("Package")?.clone();
            if !is_valid_package_name(&name) {
                return None;
            }
            Some((
                name.clone(),
                Package {
                    name,
                    title: String::new(),
                    repo: f.get("Section").cloned().unwrap_or_default(),
                    version: f.get("Version").cloned().unwrap_or_default(),
                    description: f.get("Description").cloned().unwrap_or_default(),
                    installed: false,
                    ..Default::default()
                },
            ))
        })
        .collect();
    let installed = crate::localdb::map_all();
    names
        .iter()
        .map(|n| {
            let mut p = found
                .iter()
                .find(|(k, _)| k == n)
                .map(|(_, p)| p.clone())
                .unwrap_or_else(|| Package {
                    name: n.clone(),
                    repo: "external".into(),
                    ..Package::default()
                });
            match installed.get(n) {
                Some(local) => {
                    let newer = crate::vercmp::vercmp(&p.version, &local.version)
                        == std::cmp::Ordering::Greater;
                    p.installed = true;
                    p.set_installed_version(local.version.clone(), newer);
                }
                None => {
                    p.installed = false;
                    p.set_installed_version(String::new(), false);
                }
            }
            p
        })
        .collect()
}

pub fn available_names() -> std::collections::HashSet<String> {
    let out = run("apt-cache", &["pkgnames"], T_SEARCH);
    out.stdout
        .lines()
        .map(str::trim)
        .filter(|n| is_valid_package_name(n))
        .map(String::from)
        .collect()
}

pub fn exact(name: &str) -> Package {
    packages_by_name(&[name.to_string()]).into_iter().next().unwrap_or_default()
}

/// `apt-cache search` gives names + one-line descriptions; details come from
/// one batched `apt-cache show` (same ranking rules as pacman search).
pub fn search(query: &str) -> Vec<Package> {
    let words: Vec<&str> = query.split_whitespace().filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let out = run("apt-cache", &{
        let mut a = vec!["search"];
        a.extend(words);
        a
    }, T_SEARCH);
    let names: Vec<String> = out
        .stdout
        .lines()
        .filter_map(|l| l.split_once(" - ").map(|(n, _)| n.trim().to_string()))
        .filter(|n| is_valid_package_name(n))
        .take(SEARCH_LIMIT)
        .collect();
    let needle = normalize(query);
    let mut found = packages_by_name(&names);
    found.retain(|p| {
        normalize(&p.name).contains(&needle)
            || (tux_abi::text::contains_arabic(query) && normalize(&p.description).contains(&needle))
    });
    found.sort_by(|a, b| {
        let rank = |p: &Package| {
            let n = normalize(&p.name);
            if n == needle { 0 } else if n.starts_with(&needle) { 1 } else { 2 }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.name.len().cmp(&b.name.len())).then_with(|| a.name.cmp(&b.name))
    });
    found.truncate(SEARCH_LIMIT);
    found
}

/// Parse `Inst <name> [old] (<new> <repo> [<arch>])` lines from `-s`.
pub fn plan_names(out: &Captured) -> Vec<String> {
    let mut names = Vec::new();
    for line in out.stdout.lines() {
        let Some(rest) = line.strip_prefix("Inst ") else { continue };
        let name = rest.split_whitespace().next().unwrap_or("");
        if is_valid_package_name(name) && !names.iter().any(|n: &String| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

fn plan_for(targets: &[String]) -> Captured {
    if targets.is_empty() {
        return Captured::default();
    }
    let mut args = vec!["-s", "install"];
    for t in targets {
        args.push(t);
    }
    run("apt-get", &args, T_PLAN)
}

/// Real install plan (names + download sizes), one `-s` call, then one
/// `apt-cache show` for installed sizes — the same two-step shape as pacman.
/// One batched `apt-cache show` for many names (no process per package).
fn show_many(names: &[String]) -> std::collections::HashMap<String, crate::info::Fields> {
    if names.is_empty() {
        return std::collections::HashMap::new();
    }
    let mut args = vec!["show", "--no-all-versions"];
    for n in names {
        args.push(n);
    }
    let out = run("apt-cache", &args, T_INFO);
    parse_stanzas(&out.stdout)
        .into_iter()
        .filter_map(|f| f.get("Package").cloned().map(|n| (n, f)))
        .collect()
}

fn show_one(name: &str) -> crate::info::Fields {
    show_many(&[name.to_string()]).remove(name).unwrap_or_default()
}

pub fn details(name: &str) -> PackageDetails {
    let mut d = PackageDetails::default();
    if !is_valid_package_name(name) {
        return d;
    }
    let installed = crate::localdb::installed_names();
    let target_stanza = show_one(name);
    let (is_meta_flag, members) = (
        is_meta(&target_stanza),
        crate::info::depends_names(target_stanza.get("Depends").map(String::as_str).unwrap_or("")),
    );
    d.is_meta = is_meta_flag;

    let mut planned = plan_names(&plan_for(&[name.to_string()]));
    if is_meta_flag && planned.is_empty() {
        planned = plan_names(&plan_for(&members));
    }
    if planned.is_empty() && !is_meta_flag {
        d.plan_ok = false;
        if let Some(p) = crate::localdb::read_one(name) {
            d.app_size = p.installed_size;
            d.total_installed = p.installed_size;
        }
        return d;
    }

    // One batched apt-cache show for the whole plan.
    let shown = show_many(&planned);
    let mut deps = Vec::new();
    let mut download_of = std::collections::HashMap::new();
    for p in &planned {
        let stanza = shown.get(p).cloned().unwrap_or_default();
        let isz = installed_size_kib(&stanza) * 1024;
        let dl = download_size(&stanza);
        download_of.insert(p.clone(), dl);
        let already = installed.contains(p);
        d.total_installed += isz;
        if !already {
            d.total_download += dl;
            d.net_upgrade += isz;
        }
        if p == name {
            d.app_size = isz;
            continue;
        }
        if already {
            d.installed_deps += isz;
        } else {
            d.new_deps += isz;
        }
        deps.push(Dependency { name: p.clone(), size_bytes: isz, installed: already });
    }
    if is_meta_flag {
        let member_shown = show_many(&members);
        let member_infos = packages_by_name(&members);
        let mut ms: Vec<MetaMember> = member_infos
            .into_iter()
            .map(|p| {
                let already = installed.contains(&p.name);
                let stanza = member_shown.get(&p.name).cloned().unwrap_or_default();
                let dl = download_of.get(&p.name).copied().unwrap_or(0);
                MetaMember {
                    name: p.name.clone(),
                    repo: p.repo.clone(),
                    version: p.version.clone(),
                    description: p.description.clone(),
                    installed: already,
                    installed_size: installed_size_kib(&stanza) * 1024,
                    download_size: dl,
                    will_install: !already && download_of.contains_key(&p.name),
                }
            })
            .collect();
        ms.sort_by(|a, b| b.installed.cmp(&a.installed).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        d.members = ms;
    }
    deps.sort_by_key(|x| !x.installed);
    d.dependencies = deps;
    d.plan_ok = true;
    d
}

pub fn installed_packages() -> Vec<Package> {
    crate::localdb::read_all()
        .into_iter()
        .filter(|p| !p.auto_installed)
        .map(|p| {
            let installed_version = p.version;
            let mut pkg = Package {
                name: p.name,
                title: String::new(),
                repo: String::new(),
                version: installed_version.clone(),
                description: p.description,
                installed: true,
                ..Default::default()
            };
            pkg.set_installed_version(installed_version, false);
            pkg
        })
        .collect()
}

pub fn updates() -> Result<Vec<UpdateEntry>, String> {
    let out = run("apt-get", &["-s", "upgrade"], T_CHECK);
    if out.timed_out {
        return Err("apt timed out while checking updates".into());
    }
    let mut entries = Vec::new();
    for line in out.stdout.lines() {
        let Some(rest) = line.strip_prefix("Inst ") else { continue };
        let mut it = rest.split_whitespace();
        let Some(name) = it.next() else { continue };
        let rest = it.collect::<Vec<_>>().join(" ");
        let (old, new) = if let Some(start) = rest.find('(') {
            let body = &rest[start + 1..];
            let new = body.split_whitespace().next().unwrap_or("").to_string();
            (String::new(), new)
        } else {
            (String::new(), String::new())
        };
        if is_valid_package_name(name) {
            entries.push(UpdateEntry { name: name.to_string(), old_version: old, new_version: new });
        }
    }
    Ok(entries)
}

/// Downgrade detection needs `apt-cache policy` per installed package and is
/// intentionally left for a later milestone (APT advertises no downgrade
/// capability yet).
pub fn downgrades() -> Result<Vec<tux_abi::DowngradeEntry>, String> {
    Ok(Vec::new())
}

pub fn local_package(path: &str) -> Result<(Package, PackageDetails, bool), String> {
    let p = std::path::Path::new(path);
    let file_name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if !p.is_absolute() || !p.is_file() || !file_name.ends_with(".deb") {
        return Err("Not an existing local .deb package file".into());
    }
    let out = run("dpkg-deb", &["--field", path, "Package", "Version", "Installed-Size"], T_INFO);
    if !out.success() {
        return Err(format!("Cannot read the package file: {}", out.stderr.lines().next().unwrap_or("dpkg-deb failed")));
    }
    let lines: Vec<&str> = out.stdout.lines().collect();
    let package = Package {
        name: lines.first().copied().unwrap_or_default().to_string(),
        title: String::new(),
        repo: "local".into(),
        version: lines.get(1).copied().unwrap_or_default().to_string(),
        description: String::new(),
        installed: false,
        ..Default::default()
    };
    let details = PackageDetails::default();
    Ok((package, details, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIM: &str = "Reading package lists...\nBuilding dependency tree...\nReading state information...\nThe following NEW packages will be installed:\n  ca-certificates curl libcurl4\n0 upgraded, 3 newly installed, 0 to remove.\nInst ca-certificates (20260816ubuntu0.22.04.2 Ubuntu:22.04/jammy-updates [all])\nInst libcurl4 (7.81.0-1ubuntu1.30 Ubuntu:22.04/jammy-updates [amd64])\nInst curl (7.81.0-1ubuntu1.30 Ubuntu:22.04/jammy-updates [amd64])\n";

    #[test]
    fn parses_inst_lines() {
        let out = Captured { stdout: SIM.into(), ..Captured::default() };
        assert_eq!(plan_names(&out), ["ca-certificates", "libcurl4", "curl"]);
    }
}
