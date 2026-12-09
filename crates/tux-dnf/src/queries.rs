//! Read-only questions answered with dnf/rpm. Every external command goes
//! through `runner` with the generous dnf cold-start budgets.

use crate::info::{
    is_meta_from_dnf_parts, parse_installed_line, parse_rows, parse_sync_line, requires_names,
    INSTALLED_FORMAT, QUERY_FORMAT, SYNC_FORMAT,
};
use crate::runner::{run_dnf, run_rpm, Captured, T_CHECK, T_INFO, T_LIST, T_PLAN, T_SEARCH};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use tux_abi::text::{is_valid_package_name, normalize_arabic};
use tux_abi::{Dependency, MetaMember, Package, PackageDetails, UpdateEntry};

pub const SEARCH_LIMIT: usize = 200;
/// Upper bound on names sent to one `dnf repoquery` batch.
const SEARCH_CANDIDATES: usize = 400;
const META_REQUIRES_TIMEOUT: Duration = Duration::from_secs(20);

fn normalize(s: &str) -> String {
    normalize_arabic(s)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Installed packages from `rpm -qa` — there is no dpkg-status/pacman-local
/// flat file in the rpm world, so this is always one subprocess.
pub fn installed_rows() -> Vec<(String, String, String)> {
    let out = run_rpm(&["-qa", "--qf", INSTALLED_FORMAT], T_LIST);
    out.stdout
        .lines()
        .filter_map(parse_installed_line)
        .collect()
}

pub fn installed_names_set() -> HashSet<String> {
    installed_rows().into_iter().map(|(n, _, _)| n).collect()
}

pub fn installed_map() -> HashMap<String, (String, String)> {
    installed_rows()
        .into_iter()
        .map(|(n, v, s)| (n, (v, s)))
        .collect()
}

/// Repo labels for installed packages, when dnf remembers them. Failure is
/// harmless: the list falls back to an empty repo label.
fn installed_repos() -> HashMap<String, String> {
    let out = run_dnf(
        &["repoquery", "--installed", "--qf", "%{name}|%{repoid}\n"],
        T_LIST,
    );
    if out.timed_out || out.code != Some(0) {
        return HashMap::new();
    }
    out.stdout
        .lines()
        .filter_map(|l| {
            let (name, repo) = l.split_once('|')?;
            let name = name.trim();
            is_valid_package_name(name).then(|| (name.to_string(), repo.trim().to_string()))
        })
        .collect()
}

/// Explicitly installed packages. `dnf repoquery --userinstalled` is the
/// rpm-world equivalent of pacman's `%REASON%` / apt's Auto-Installed flag.
/// If the query fails we return None and the caller lists everything rather
/// than showing an empty Installed tab.
fn userinstalled_set() -> Option<HashSet<String>> {
    let out = run_dnf(
        &[
            "repoquery",
            "--installed",
            "--userinstalled",
            "--qf",
            "%{name}\n",
        ],
        T_LIST,
    );
    if out.timed_out || out.code != Some(0) {
        return None;
    }
    Some(
        out.stdout
            .lines()
            .map(str::trim)
            .filter(|n| is_valid_package_name(n))
            .map(String::from)
            .collect(),
    )
}

fn fallback_package(
    name: &str,
    installed: &HashSet<String>,
    installed_details: &HashMap<String, (String, String)>,
) -> Package {
    if installed.contains(name) {
        if let Some((version, summary)) = installed_details.get(name) {
            return Package {
                name: name.to_string(),
                repo: "local".into(),
                version: version.clone(),
                description: summary.clone(),
                installed: true,
                ..Default::default()
            };
        }
    }
    Package {
        name: name.to_string(),
        repo: "external".into(),
        version: "unknown".into(),
        description: "Not found in the enabled dnf repositories.".into(),
        installed: installed.contains(name),
        ..Default::default()
    }
}

/// One batched `dnf repoquery` for all names. The result has exactly one
/// entry per requested name, in order.
pub fn packages_by_name(names: &[String]) -> Vec<Package> {
    let valid: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| is_valid_package_name(n))
        .collect();
    let local_rows = installed_rows();
    let installed: HashSet<String> = local_rows.iter().map(|(n, _, _)| n.clone()).collect();
    let installed_details: HashMap<String, (String, String)> = local_rows
        .into_iter()
        .map(|(n, v, s)| (n, (v, s)))
        .collect();
    let mut found: HashMap<String, Package> = HashMap::new();

    if !valid.is_empty() {
        let mut args = vec!["repoquery", "--qf", QUERY_FORMAT];
        args.extend(valid.iter().copied());
        for row in parse_rows(&run_dnf(&args, T_INFO).stdout) {
            found.entry(row.name.clone()).or_insert_with(|| Package {
                name: row.name,
                repo: row.repo,
                version: row.version,
                description: row.summary,
                installed: false,
                ..Default::default()
            });
        }
    }

    names
        .iter()
        .map(|n| {
            let mut p = found
                .remove(n.as_str())
                .unwrap_or_else(|| fallback_package(n, &installed, &installed_details));
            p.installed = installed.contains(n.as_str());
            match installed_details.get(n.as_str()) {
                Some((local, _)) => {
                    let newer = crate::vercmp::vercmp_cmp(&p.version, local)
                        == std::cmp::Ordering::Greater;
                    p.set_installed_version(local.clone(), newer);
                }
                None => p.set_installed_version(String::new(), false),
            }
            p
        })
        .collect()
}

pub fn exact(name: &str) -> Package {
    packages_by_name(&[name.to_string()])
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn strip_arch(token: &str) -> &str {
    const ARCHES: [&str; 11] = [
        "x86_64", "i686", "i386", "aarch64", "noarch", "ppc64le", "s390x", "armv7hl", "armv6hl",
        "riscv64", "src",
    ];
    for arch in ARCHES {
        if let Some(stem) = token.strip_suffix(&format!(".{arch}")) {
            if !stem.is_empty() {
                return stem;
            }
        }
    }
    token
}

/// Names from `dnf search` output.
///
/// dnf4 prints section headers (`Name Exactly Matched: …`) followed by
/// `name.arch : summary`. dnf5 prints a repository-loading preamble, then
/// `Matched fields: …` headers and ` name.arch<TAB>summary` rows — no ` : `
/// separator at all. Every result row (and only a result row) starts with a
/// `name.arch` token, so the architecture suffix is the reliable marker;
/// preamble, progress and section lines are skipped.
pub fn parse_search_names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in text.lines() {
        let line = tux_abi::text::strip_ansi(raw);
        let line = line.trim();
        if line.is_empty() || line.contains(" | ") {
            continue;
        }
        let Some(first) = line.split_whitespace().next() else {
            continue;
        };
        let token = strip_arch(first);
        if token == first || !is_valid_package_name(token) {
            continue;
        }
        if seen.insert(token.to_string()) {
            out.push(token.to_string());
        }
    }
    out
}

/// `dnf search`, then one batched repoquery for full rows. The same ranking
/// rule as pacman/apt: exact name, prefix, then shorter names. dnf5 matches
/// **both names and summaries**, so its rows are trusted as-is (the catalog
/// allow-list later decides which of them the store shows); they are only
/// bounded so a one-letter query cannot pass tens of thousands of arguments
/// to `repoquery`.
pub fn search(query: &str) -> Vec<Package> {
    let words: Vec<&str> = query.split_whitespace().filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["search"];
    args.extend(words.iter().copied());
    let out = run_dnf(&args, T_SEARCH);
    let names = parse_search_names(&out.stdout);
    let needle = normalize(query);
    let candidates = search_candidates(names, &needle);
    let mut found = packages_by_name(&candidates);
    found.sort_by(|a, b| {
        let rank = |p: &Package| {
            let n = normalize(&p.name);
            if n == needle {
                0
            } else if n.starts_with(&needle) {
                1
            } else {
                2
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.name.len().cmp(&b.name.len()))
            .then_with(|| a.name.cmp(&b.name))
    });
    found.truncate(SEARCH_LIMIT);
    found
}

/// trim to the names worth one batch of `dnf repoquery`: name matches first,
/// shortest summary matches after them.
fn search_candidates(names: Vec<String>, needle: &str) -> Vec<String> {
    let mut name_matches: Vec<String> = Vec::new();
    let mut summary_matches: Vec<String> = Vec::new();
    for name in names {
        if normalize(&name).contains(needle) {
            name_matches.push(name);
        } else {
            summary_matches.push(name);
        }
    }
    name_matches.sort_by_key(|n| n.len());
    name_matches.truncate(SEARCH_CANDIDATES);
    summary_matches.sort_by_key(|n| n.len());
    summary_matches.truncate(SEARCH_CANDIDATES - name_matches.len());
    name_matches.extend(summary_matches);
    name_matches
}

/// Names in the transaction summary table of `dnf install --assumeno`.
/// Handles both dnf4's `name  arch  version  repo  size` columns and dnf5's
/// `name.arch  version  repo  size` rows.
pub fn parse_plan(text: &str) -> Vec<String> {
    const HEADERS: [&str; 10] = [
        "installing:",
        "installing dependencies:",
        "installing weak dependencies:",
        "upgrading:",
        "downgrading:",
        "reinstalling:",
        "removing:",
        "replacing:",
        "obsoleting:",
        "installing group/module packages:",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut in_table = false;
    for raw in text.lines() {
        let line = tux_abi::text::strip_ansi(raw);
        let line = line.trim();
        if line.is_empty() || line.starts_with('=') || line.starts_with("---") {
            continue;
        }
        let lower = line.to_lowercase();
        if HEADERS.iter().any(|h| lower == *h) {
            in_table = true;
            continue;
        }
        if lower.starts_with("transaction summary")
            || lower.starts_with("total download size")
            || lower.starts_with("installed size")
            || lower.starts_with("complete!")
        {
            in_table = false;
            continue;
        }
        if !in_table {
            continue;
        }
        let mut it = line.split_whitespace();
        let (Some(first), Some(second)) = (it.next(), it.next()) else {
            continue;
        };
        let name = if strip_arch(first) != first {
            strip_arch(first)
        } else if strip_arch(second) != second || is_arch(second) {
            first
        } else {
            continue;
        };
        if is_valid_package_name(name) && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

fn is_arch(token: &str) -> bool {
    matches!(
        token,
        "x86_64" | "i686" | "i386" | "aarch64" | "noarch" | "ppc64le" | "s390x" | "armv7hl"
    )
}

fn plan_for(targets: &[String]) -> Vec<String> {
    if targets.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["install", "--assumeno", "--best", "--"];
    args.extend(targets.iter().map(String::as_str));
    let out = run_dnf(&args, T_PLAN);
    let mut planned = parse_plan(&out.stdout);
    if planned.is_empty() {
        // Fallback mapping row: repoquery's resolved requirements. One
        // extra process only when the transaction table could not be parsed.
        let mut args = vec!["repoquery", "--requires", "--resolve", "--qf", "%{name}\n"];
        args.extend(targets.iter().map(String::as_str));
        let fallback = run_dnf(&args, T_PLAN);
        for line in fallback.stdout.lines() {
            let name = line.trim();
            if is_valid_package_name(name) && !planned.iter().any(|n| n == name) {
                planned.push(name.to_string());
            }
        }
        for target in targets {
            if is_valid_package_name(target) && !planned.iter().any(|n| n == target) {
                planned.push(target.clone());
            }
        }
    }
    planned
}

fn metadata_for(names: &[String]) -> HashMap<String, crate::info::Row> {
    if names.is_empty() {
        return HashMap::new();
    }
    let mut args = vec!["repoquery", "--qf", QUERY_FORMAT];
    args.extend(names.iter().map(String::as_str));
    let mut map = HashMap::new();
    for row in parse_rows(&run_dnf(&args, T_INFO).stdout) {
        map.entry(row.name.clone()).or_insert(row);
    }
    map
}

/// `%{requires}` of one package; falls back to `rpm -q --requires` for an
/// installed package that no repository carries.
fn requires_of(name: &str) -> String {
    let out = run_dnf(
        &["repoquery", "--qf", "%{name}|%{requires}\n", name],
        META_REQUIRES_TIMEOUT,
    );
    for line in out.stdout.lines() {
        if let Some((n, requires)) = line.split_once('|') {
            if n.trim() == name {
                return requires.trim().to_string();
            }
        }
    }
    let rpm = run_rpm(&["-q", "--requires", name], META_REQUIRES_TIMEOUT);
    rpm.stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn installed_size_of(name: &str) -> u64 {
    let out = run_rpm(&["-q", "--qf", "%{SIZE}", name], T_INFO);
    out.stdout.trim().parse().unwrap_or(0)
}

pub fn details(name: &str) -> PackageDetails {
    let mut d = PackageDetails::default();
    if !is_valid_package_name(name) {
        return d;
    }
    let installed = installed_names_set();
    let target_row = metadata_for(&[name.to_string()]).remove(name);
    let requires = if target_row.is_some() || installed.contains(name) {
        requires_of(name)
    } else {
        String::new()
    };
    // comps membership is not known on an ordinary package page; the
    // near-zero %{SIZE} rule is the primary signal there.
    let target_size = target_row.as_ref().map_or(0, |r| r.installed_size);
    let is_meta = if target_row.is_some() {
        is_meta_from_dnf_parts(target_size, false, &requires)
    } else {
        let size = installed_size_of(name);
        is_meta_from_dnf_parts(size, false, &requires)
    };
    d.is_meta = is_meta;
    let member_names = requires_names(&requires);

    let mut planned = plan_for(&[name.to_string()]);
    if is_meta && planned.is_empty() {
        planned = plan_for(&member_names);
    }
    if planned.is_empty() {
        if installed.contains(name) || target_row.is_some() {
            let size = target_row
                .as_ref()
                .map_or_else(|| installed_size_of(name), |r| r.installed_size);
            d.app_size = size;
            d.total_installed = size;
        }
        return d;
    }

    let rows = metadata_for(&planned);
    if is_meta {
        let member_rows = metadata_for(&member_names);
        let member_packages = packages_by_name(&member_names);
        let mut members: Vec<MetaMember> = member_packages
            .into_iter()
            .map(|p| {
                let row = member_rows.get(&p.name);
                let already = installed.contains(&p.name);
                MetaMember {
                    name: p.name.clone(),
                    repo: p.repo.clone(),
                    version: p.version.clone(),
                    description: p.description.clone(),
                    installed: already,
                    installed_size: row.map_or(0, |r| r.installed_size),
                    download_size: row.map_or(0, |r| r.download_size),
                    will_install: !already,
                }
            })
            .collect();
        members.sort_by(|a, b| {
            b.installed
                .cmp(&a.installed)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        d.members = members;
    }

    let mut deps = Vec::new();
    for p in &planned {
        let row = rows.get(p);
        let isz = row.map_or(0, |r| r.installed_size);
        let dl = row.map_or(0, |r| r.download_size);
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
        deps.push(Dependency {
            name: p.clone(),
            size_bytes: isz,
            installed: already,
        });
    }
    if d.app_size == 0 {
        d.app_size = target_row.map_or_else(|| installed_size_of(name), |r| r.installed_size);
    }
    deps.sort_by_key(|x| !x.installed);
    d.dependencies = deps;
    d.plan_ok = true;
    d
}

pub fn installed_packages() -> Vec<Package> {
    let explicit = userinstalled_set();
    let repos = installed_repos();
    let mut list: Vec<Package> = installed_rows()
        .into_iter()
        .filter(|(n, _, _)| explicit.as_ref().is_none_or(|s| s.contains(n)))
        .map(|(name, version, description)| {
            let mut pkg = Package {
                repo: repos.get(&name).cloned().unwrap_or_default(),
                name,
                version: version.clone(),
                description,
                installed: true,
                ..Default::default()
            };
            pkg.set_installed_version(version, false);
            pkg
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

/// Parse `dnf check-update` rows: `name.arch  new-version  repository`.
pub fn parse_check_update(
    text: &str,
    installed: &HashMap<String, (String, String)>,
) -> Vec<UpdateEntry> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = tux_abi::text::strip_ansi(raw);
        let line = line.trim();
        if line.is_empty()
            || line.starts_with("Last metadata expiration")
            || line.starts_with("Obsoleting")
            || line.starts_with("Security:")
        {
            continue;
        }
        let mut it = line.split_whitespace();
        let (Some(name), Some(new), Some(_repo)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let name = strip_arch(name);
        if !is_valid_package_name(name) {
            continue;
        }
        let old = installed
            .get(name)
            .map(|(v, _)| v.clone())
            .unwrap_or_default();
        out.push(UpdateEntry {
            name: name.to_string(),
            old_version: old,
            new_version: new.to_string(),
        });
    }
    out
}

pub fn updates() -> Result<Vec<UpdateEntry>, String> {
    let out = run_dnf(&["check-update"], T_CHECK);
    let installed = installed_map();
    let entries = parse_check_update(&out.stdout, &installed);
    if !entries.is_empty() {
        return Ok(entries);
    }
    if out.timed_out {
        return Err("dnf timed out while checking updates".into());
    }
    match out.code {
        // 100 = updates available, 0 = none.
        Some(0 | 100) => Ok(entries),
        _ => Err(format!(
            "Update check failed: {}",
            out.stderr
                .lines()
                .next()
                .unwrap_or("dnf check-update failed")
                .trim()
        )),
    }
}

/// Every `(repository, package, version)` row from `dnf repoquery`.
pub fn sync_packages() -> Result<Vec<(String, String, String)>, String> {
    let out = run_dnf(&["repoquery", "--qf", SYNC_FORMAT], T_LIST);
    if out.timed_out {
        return Err("Timed out while reading the dnf repositories".into());
    }
    if out.code != Some(0) && out.stdout.is_empty() {
        return Err(format!(
            "Cannot read the dnf repositories: {}",
            out.stderr
                .lines()
                .next()
                .unwrap_or("dnf repoquery failed")
                .trim()
        ));
    }
    Ok(out.stdout.lines().filter_map(parse_sync_line).collect())
}

/// `name -> (repo, version)`, first repository wins — the same rule as
/// `pacman -Sl` and `sync_versions_parse_keeps_first_repository`.
pub fn parse_sync_versions(text: &str) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    for line in text.lines() {
        if let Some((repo, name, version)) = parse_sync_line(line) {
            map.entry(name).or_insert((repo, version));
        }
    }
    map
}

pub fn sync_versions() -> Result<HashMap<String, (String, String)>, String> {
    let packages = sync_packages()?;
    let mut map = HashMap::new();
    for (repo, name, version) in packages {
        map.entry(name).or_insert((repo, version));
    }
    Ok(map)
}

/// Installed packages whose local version is newer than the version in the
/// enabled repositories. dnf can only downgrade to an older build that is
/// still reachable (cache or archive/vault repo); this detector reports the
/// candidates, not whether the older RPM is downloadable.
pub fn downgrades() -> Result<Vec<tux_abi::DowngradeEntry>, String> {
    let sync = sync_versions()?;
    let installed = installed_map();
    let mut out: Vec<tux_abi::DowngradeEntry> = installed
        .into_iter()
        .filter_map(|(name, (local, _))| {
            let (repo, repo_version) = sync.get(&name)?;
            (crate::vercmp::rpmvercmp(&local, repo_version) == std::cmp::Ordering::Greater).then(
                || tux_abi::DowngradeEntry {
                    name,
                    repo: repo.clone(),
                    local_version: local,
                    repo_version: repo_version.clone(),
                },
            )
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn local_package(path: &str) -> Result<(Package, PackageDetails, bool), String> {
    let file = Path::new(path);
    let file_name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if !file.is_absolute() || !file.is_file() || !file_name.ends_with(".rpm") {
        return Err("Not an existing local .rpm package file".into());
    }
    let out = run_rpm(
        &[
            "-qp",
            "--qf",
            "%{NAME}|%{EPOCHNUM}:%{VERSION}-%{RELEASE}|%{SUMMARY}|%{SIZE}",
            "--",
            path,
        ],
        T_INFO,
    );
    if out.code != Some(0) {
        return Err(format!(
            "Cannot read the package file: {}",
            out.stderr.lines().next().unwrap_or("rpm -qp failed").trim()
        ));
    }
    let mut it = out.stdout.trim().splitn(4, '|');
    let name = it.next().unwrap_or("").trim();
    let version = it.next().unwrap_or("").trim();
    let summary = it.next().unwrap_or("").trim();
    let size = it.next().unwrap_or("").trim().parse::<u64>().unwrap_or(0);
    if !is_valid_package_name(name) {
        return Err("rpm did not report a valid package name".into());
    }
    let installed = installed_map();
    let reinstall = installed.get(name).is_some_and(|(v, _)| {
        crate::info::normalize_version(v) == crate::info::normalize_version(version)
    });
    let package = Package {
        name: name.to_string(),
        repo: "local".into(),
        version: crate::info::normalize_version(version),
        description: summary.to_string(),
        installed: installed.contains_key(name),
        ..Default::default()
    };
    let details = PackageDetails {
        app_size: size,
        total_installed: size,
        plan_ok: false,
        ..Default::default()
    };
    Ok((package, details, reinstall))
}

/// A small helper used by taxonomy and tests.
pub fn first_line(out: &Captured) -> String {
    out.stderr
        .lines()
        .next()
        .unwrap_or("dnf failed")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_output_parses_both_dnf_styles() {
        let text = "\
Last metadata expiration check: 0:01:00 ago.
======================== Name Exactly Matched: bash ========================
bash.x86_64 : The GNU Bourne Again shell
======================== Name Matched: bash-completion ====================
bash-completion.noarch : Programmable completion for Bash
";
        assert_eq!(parse_search_names(text), ["bash", "bash-completion"]);

        // Real dnf5 output: repository preamble, `Matched fields:` headers,
        // tab-separated rows, and i686/x86_64 duplicates of the same name.
        let dnf5 = "\
Updating and loading repositories:
 Fedora 45 - x86_64 - Updates           100% |  38.6 KiB/s |   6.1 KiB |  00m00s
Repositories loaded.
Matched fields: name, summary
 ImageMagick.i686\tAn X application for displaying and manipulating images
 ImageMagick.x86_64\tAn X application for displaying and manipulating images
 ImageMagick-c++.i686\tImageMagick Magick++ library (C++ bindings)
 ImageMagick-c++.x86_64\tImageMagick Magick++ library (C++ bindings)
 SDL2_image.x86_64\tImage loading library for SDL
";
        assert_eq!(
            parse_search_names(dnf5),
            ["ImageMagick", "ImageMagick-c++", "SDL2_image"]
        );

        let no_match = "\
Updating and loading repositories:
Repositories loaded.
No matches found.
";
        assert!(parse_search_names(no_match).is_empty());

        // dnf4 result rows still parse when the summary is missing/empty.
        assert_eq!(parse_search_names("bash.x86_64 :\n"), ["bash"]);
    }

    #[test]
    fn search_candidates_put_name_matches_first_and_bound_the_batch() {
        let names = vec![
            "firefox".to_string(),
            "webapp".to_string(),
            "x".to_string(),
            "web".to_string(),
        ];
        assert_eq!(
            search_candidates(names, "web"),
            ["web", "webapp", "x", "firefox"]
        );

        let many: Vec<String> = (0..(SEARCH_CANDIDATES + 50))
            .map(|i| format!("web{i}"))
            .collect();
        assert_eq!(search_candidates(many, "web").len(), SEARCH_CANDIDATES);
    }

    #[test]
    fn plan_parses_dnf4_and_dnf5_tables() {
        let dnf4 = "\
Dependencies resolved.
================================================================================
 Package          Arch    Version              Repository      Size
================================================================================
Installing:
 bash             x86_64  5.1.8-5.fc38         fedora         1.6 M
Installing dependencies:
 glibc            x86_64  2.37-4.fc38          fedora         6.1 M

Transaction Summary
================================================================================
Install  2 Packages
";
        assert_eq!(parse_plan(dnf4), ["bash", "glibc"]);

        let dnf5 = "\
Package          Arch   Version         Repository   Size
Installing:
 bash.x86_64      x86_64 5.1.8-5.fc38    fedora       1.6 M
Transaction Summary:
 Installing: 1 package
";
        assert_eq!(parse_plan(dnf5), ["bash"]);
    }

    #[test]
    fn sync_versions_parse_keeps_first_repository() {
        let text = "fedora|foo|0:1.0-1.fc38\nupdates|foo|0:2.0-1.fc38\nupdates|bar|0:3.0-2.fc38\n";
        let map = parse_sync_versions(text);
        assert_eq!(
            map.get("foo"),
            Some(&("fedora".to_string(), "0:1.0-1.fc38".to_string()))
        );
        assert_eq!(
            map.get("bar"),
            Some(&("updates".to_string(), "0:3.0-2.fc38".to_string()))
        );
    }

    #[test]
    fn check_update_parse_fills_old_version() {
        let installed = HashMap::from([(
            "bash".to_string(),
            ("0:5.1.8-5.fc38".to_string(), String::new()),
        )]);
        let text = "\
Last metadata expiration check: 0:00:01 ago.
bash.x86_64        5.1.8-6.fc38        updates
";
        let u = parse_check_update(text, &installed);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].name, "bash");
        assert_eq!(u[0].old_version, "0:5.1.8-5.fc38");
        assert_eq!(u[0].new_version, "5.1.8-6.fc38");
    }
}
