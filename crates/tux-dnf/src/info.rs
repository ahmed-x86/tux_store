//! Parsers for `dnf repoquery` / `rpm` output.
//!
//! `dnf repoquery --info` is block-oriented (`Key : value`, blank line between
//! packages), like `pacman -Si`. For the hot paths we prefer a fixed
//! `--queryformat` because it is stable across dnf4 and dnf5; both parsers
//! live here.

use std::collections::HashMap;
use tux_abi::text::is_valid_package_name;

pub type Fields = HashMap<String, String>;

/// Stable one-line format used by `packages_by_name`, `repo_packages`, etc.
/// `%{installsize}` is the installed size in bytes and `%{downloadsize}` the
/// download size, exactly what the details page needs.
pub const QUERY_FORMAT: &str =
    "%{name}|%{repoid}|%{epoch}:%{version}-%{release}|%{installsize}|%{downloadsize}|%{summary}\n";

/// Repository, name, full version — used for the downgrade detector and the
/// taxonomy index. The first repository carrying a name wins.
pub const SYNC_FORMAT: &str = "%{repoid}|%{name}|%{epoch}:%{version}-%{release}\n";

/// Installed packages, read with `rpm -qa`. There is no flat-file analogue of
/// dpkg's `status` or pacman's local directory in the rpm world.
pub const INSTALLED_FORMAT: &str = "%{NAME}|%{EPOCHNUM}:%{VERSION}-%{RELEASE}|%{SUMMARY}\n";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub repo: String,
    pub version: String,
    pub installed_size: u64,
    pub download_size: u64,
    pub summary: String,
}

/// dnf reports a missing epoch as `None` or `(none)`; rpm may leave it empty.
/// Normalise it to `0` before `rpmvercmp` sees it.
pub fn normalize_version(v: &str) -> String {
    let v = v.trim();
    let (epoch, rest) = match v.split_once(':') {
        Some((e, r)) => (e.trim(), r),
        None => return v.to_string(),
    };
    if epoch.is_empty() || epoch.eq_ignore_ascii_case("none") || epoch == "(none)" {
        format!("0:{rest}")
    } else {
        v.to_string()
    }
}

/// One `QUERY_FORMAT` line. Malformed lines are ignored.
pub fn parse_row(line: &str) -> Option<Row> {
    let mut it = line.splitn(6, '|');
    let name = it.next()?.trim();
    let repo = it.next()?.trim();
    let version = it.next()?.trim();
    let size = it.next()?.trim();
    let download = it.next()?.trim();
    let summary = it.next().unwrap_or("").trim();
    if !is_valid_package_name(name) {
        return None;
    }
    Some(Row {
        name: name.to_string(),
        repo: repo.to_string(),
        version: normalize_version(version),
        installed_size: parse_size(size),
        download_size: parse_size(download),
        summary: summary.to_string(),
    })
}

pub fn parse_rows(text: &str) -> Vec<Row> {
    text.lines().filter_map(parse_row).collect()
}

/// One `SYNC_FORMAT` line: `(repository, package, version)`.
pub fn parse_sync_line(line: &str) -> Option<(String, String, String)> {
    let mut it = line.splitn(3, '|');
    let repo = it.next()?.trim();
    let name = it.next()?.trim();
    let version = it.next()?.trim();
    if repo.is_empty() || !is_valid_package_name(name) {
        return None;
    }
    Some((
        repo.to_string(),
        name.to_string(),
        normalize_version(version),
    ))
}

/// One `INSTALLED_FORMAT` line from `rpm -qa`.
pub fn parse_installed_line(line: &str) -> Option<(String, String, String)> {
    let mut it = line.splitn(3, '|');
    let name = it.next()?.trim();
    let version = it.next()?.trim();
    let summary = it.next().unwrap_or("").trim();
    if !is_valid_package_name(name) {
        return None;
    }
    Some((
        name.to_string(),
        normalize_version(version),
        summary.to_string(),
    ))
}

/// Split `dnf repoquery --info` output into one field map per package.
/// Continuation lines (indented, or simply without `Key :`) are joined.
pub fn parse_info(text: &str) -> Vec<Fields> {
    let mut out = Vec::new();
    let mut cur = Fields::new();
    let mut key = String::new();

    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            key.clear();
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(v) = cur.get_mut(&key) {
                v.push(' ');
                v.push_str(line.trim());
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            key = k.trim().to_string();
            cur.insert(key.clone(), v.trim().to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A `dnf repoquery --info` block. The epoch/release are combined into the
/// same `epoch:version-release` shape as the queryformat path.
pub fn row_from_fields(f: &Fields) -> Option<Row> {
    let name = f.get("Name")?.trim();
    if !is_valid_package_name(name) {
        return None;
    }
    let epoch = f
        .get("Epoch")
        .map(String::as_str)
        .filter(|e| !e.is_empty())
        .unwrap_or("0");
    let version = f.get("Version").map(String::as_str).unwrap_or("");
    let release = f.get("Release").map(String::as_str).unwrap_or("");
    let full = if release.is_empty() {
        format!("{epoch}:{version}")
    } else {
        format!("{epoch}:{version}-{release}")
    };
    Some(Row {
        name: name.to_string(),
        repo: f.get("Repository").cloned().unwrap_or_default(),
        version: normalize_version(&full),
        installed_size: parse_size(f.get("Size").map(String::as_str).unwrap_or("")),
        download_size: parse_size(
            f.get("Download Size")
                .or_else(|| f.get("DownloadSize"))
                .map(String::as_str)
                .unwrap_or(""),
        ),
        summary: f
            .get("Summary")
            .or_else(|| f.get("Description"))
            .cloned()
            .unwrap_or_default(),
    })
}

/// `"1.2 M"`, `"150 k"`, `"1.2 GiB"`, `"42"` → bytes. dnf uses binary units
/// for these tables; an unknown suffix means the value is already bytes.
pub fn parse_size(s: &str) -> u64 {
    let s = s.trim();
    if s.is_empty() {
        return 0;
    }
    let mut it = s.split_whitespace();
    let Some(first) = it.next() else { return 0 };
    let (num, suffix) = match it.next() {
        Some(unit) => (first, unit),
        None => {
            // `1.2M` without a space.
            let split = first
                .char_indices()
                .find(|(_, c)| c.is_ascii_alphabetic())
                .map(|(i, _)| i);
            match split {
                Some(i) => (&first[..i], &first[i..]),
                None => (first, ""),
            }
        }
    };
    let Ok(num) = num.parse::<f64>() else {
        return 0;
    };
    let mult = match suffix.to_ascii_lowercase().as_str() {
        "b" | "" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (num * mult).round() as u64
}

/// Direct requirement names from rpm's `%{requires}` / `Requires:` field.
///
/// `%{requires}` is a whitespace/comma separated list where a constraint may
/// be written as `glibc >= 2.28`. File requirements (`/bin/sh`), rpmlib
/// capabilities (`rpmlib(PayloadFilesHavePrefix)`) and rich dependencies
/// (`(foo if bar)`) are not package names and are dropped.
pub fn requires_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut tokens = text.split_whitespace().peekable();
    let is_op = |s: &str| {
        matches!(s, "<" | "<=" | "=" | "==" | ">=" | ">")
            || (s.starts_with('<') || s.starts_with('>') || s.starts_with('='))
    };

    while let Some(raw) = tokens.next() {
        let token = raw.trim_matches(',').trim_end_matches(')');
        if token.is_empty() {
            continue;
        }
        if token.starts_with('(') {
            // A rich dependency: `(foo if bar)`, `(a and b)`. Consume the
            // whole group, never a word from inside it.
            if !token.ends_with(')') {
                for next in tokens.by_ref() {
                    if next.trim_matches(',').ends_with(')') {
                        break;
                    }
                }
            }
            continue;
        }
        if token.starts_with('/') || token.starts_with("rpmlib(") || token.starts_with("config(") {
            continue;
        }
        // If the whole token is an operator, the name was the previous token
        // (already handled) and the next token is the version.
        if is_op(token) {
            let _ = tokens.next();
            continue;
        }
        let name = token.split(['<', '>', '=']).next().unwrap_or("").trim();
        if !name.is_empty()
            && is_valid_package_name(name)
            && !name.eq_ignore_ascii_case("none")
            && !out.iter().any(|n| n == name)
        {
            out.push(name.to_string());
        }
        // `foo >= 2` — consume the operator and its version.
        if tokens.peek().is_some_and(|t| is_op(t.trim_matches(','))) {
            let _ = tokens.next();
            let _ = tokens.next();
        }
    }
    out
}

/// Threshold used for rpm's "near-zero installed size" signal. The exact size
/// is not as standardised as pacman's `0`, so a tiny package plus real
/// requirements counts. Comps-group membership is the second signal and is
/// passed in by the caller.
pub const META_SIZE_LIMIT: u64 = 8 * 1024;

/// rpm has no `Section: metapackages` and no free installed-size field like
/// apt/pacman. This is the dnf-specific heuristic:
///
/// * it must declare real requirements (a tiny package with none is not a
///   meta package), and
/// * either its installed `%{SIZE}` is near zero (<= 8 KiB), or the package is
///   a member of a comps group.
///
/// `in_comps_group` is supplied by the comps-group discovery; when it is not
/// known (ordinary package pages) the size rule is used alone.
pub fn is_meta_from_dnf_parts(installed_size: u64, in_comps_group: bool, requires: &str) -> bool {
    !requires_names(requires).is_empty() && (in_comps_group || installed_size <= META_SIZE_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_queryformat_rows() {
        let line = "bash|fedora|0:5.1.8-5.fc38|1650000|180000|The GNU Bourne Again shell";
        let r = parse_row(line).unwrap();
        assert_eq!(r.name, "bash");
        assert_eq!(r.repo, "fedora");
        assert_eq!(r.version, "0:5.1.8-5.fc38");
        assert_eq!(r.installed_size, 1_650_000);
        assert_eq!(r.download_size, 180_000);
        assert_eq!(r.summary, "The GNU Bourne Again shell");
        assert!(parse_row("not a row").is_none());
    }

    #[test]
    fn normalises_dnf_none_epochs() {
        assert_eq!(normalize_version("None:1.0-1.fc38"), "0:1.0-1.fc38");
        assert_eq!(normalize_version("(none):1.0-1"), "0:1.0-1");
        assert_eq!(normalize_version("2:1.0-1"), "2:1.0-1");
        assert_eq!(normalize_version("1.0-1"), "1.0-1");
    }

    #[test]
    fn parses_sync_rows_keeping_the_first_repo() {
        let mut map: HashMap<String, (String, String)> = HashMap::new();
        for line in ["fedora|foo|0:1.0-1.fc38", "updates|foo|0:2.0-1.fc38"] {
            let (repo, name, version) = parse_sync_line(line).unwrap();
            map.entry(name).or_insert((repo, version));
        }
        assert_eq!(
            map["foo"],
            ("fedora".to_string(), "0:1.0-1.fc38".to_string())
        );
    }

    #[test]
    fn parses_rpm_installed_rows() {
        let (name, version, summary) =
            parse_installed_line("bash|0:5.1.8-5.fc38|The GNU Bourne Again shell").unwrap();
        assert_eq!(name, "bash");
        assert_eq!(version, "0:5.1.8-5.fc38");
        assert!(summary.contains("Bourne"));
    }

    #[test]
    fn info_blocks_and_sizes() {
        let text = "Name        : bash\nEpoch       : 0\nVersion     : 5.1.8\nRelease     : 5.fc38\nRepository  : fedora\nSize        : 1.6 M\nSummary     : The GNU shell\n\nName        : tiny\nVersion     : 1\nRelease     : 1\nSize        : 0\n";
        let blocks = parse_info(text);
        assert_eq!(blocks.len(), 2);
        let row = row_from_fields(&blocks[0]).unwrap();
        assert_eq!(row.version, "0:5.1.8-5.fc38");
        assert_eq!(
            row.installed_size,
            (1.6 * 1024.0 * 1024.0f64).round() as u64
        );
        assert_eq!(parse_size("512 B"), 512);
        assert_eq!(parse_size("2.5MiB"), 2_621_440);
        assert_eq!(parse_size("junk"), 0);
    }

    #[test]
    fn requirement_cleaning() {
        assert_eq!(
            requires_names(
                "glibc >= 2.28 bash /bin/sh rpmlib(PayloadFilesHavePrefix) <= 4.0-1 rpmlib(CompressedFileNames) config(bash) (foo if bar)"
            ),
            ["glibc", "bash"]
        );
        assert!(requires_names("None").is_empty());
    }

    #[test]
    fn meta_rule_uses_size_or_comps_membership() {
        assert!(is_meta_from_dnf_parts(0, false, "bash, coreutils"));
        assert!(is_meta_from_dnf_parts(40 * 1024, true, "bash"));
        assert!(!is_meta_from_dnf_parts(40 * 1024, false, "bash"));
        assert!(!is_meta_from_dnf_parts(0, true, "None"));
    }
}
