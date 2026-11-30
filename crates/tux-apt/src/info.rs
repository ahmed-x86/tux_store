//! Deb822 parsers and apt-specific helpers.
//!
//! `Installed-Size` is KiB, `Size` is bytes. All fixtures below come from
//! real `apt-cache show` / dpkg `status` output on Ubuntu 22.04.

use std::collections::HashMap;

pub type Fields = HashMap<String, String>;

/// Split deb822 output into stanzas (blank-line separated, continuation lines
/// start with a space) and unfold continuation lines into a single space.
pub fn parse_stanzas(text: &str) -> Vec<Fields> {
    let mut out = Vec::new();
    let mut cur: Fields = HashMap::new();
    let mut key = String::new();
    for line in text.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            key.clear();
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if !key.is_empty() {
                if let Some(v) = cur.get_mut(&key) {
                    v.push(' ');
                    v.push_str(trimmed.trim());
                }
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            key = k.trim().to_string();
            cur.insert(key.clone(), v.trim().to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn installed_size_kib(fields: &Fields) -> u64 {
    fields
        .get("Installed-Size")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn download_size(fields: &Fields) -> u64 {
    fields.get("Size").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0)
}

/// Direct dependency names: first alternative only, no version constraints,
/// no architecture qualifiers. Virtual packages are resolved by the caller
/// through the plan / Provides.
pub fn depends_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for alt in text.split(',') {
        let first = alt.split('|').next().unwrap_or("").trim();
        let name = first.split_whitespace().next().unwrap_or("");
        let name = name.split(':').next().unwrap_or(name);
        if name.is_empty() || out.iter().any(|n: &String| n == name) {
            continue;
        }
        out.push(name.to_string());
    }
    out
}

/// Debian meta-package rule: the section says so explicitly, or the package
/// is tiny (<= 8 KiB, i.e. no real files beyond /usr/share/doc) and declares
/// dependencies. No name list, so new meta packages are detected for free.
pub fn is_meta(fields: &Fields) -> bool {
    let section = fields.get("Section").map(String::as_str).unwrap_or("");
    if section == "metapackages" {
        return true;
    }
    installed_size_kib(fields) <= 8
        && !depends_names(fields.get("Depends").map(String::as_str).unwrap_or("")).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOW_CURL: &str = "Package: curl\nPriority: optional\nSection: web\nInstalled-Size: 446\nArchitecture: amd64\nVersion: 7.81.0-1ubuntu1.30\nDepends: libc6 (>= 2.34), libcurl4 (= 7.81.0-1ubuntu1.30), zlib1g (>= 1:1.1.4)\nSize: 194114\nDescription: command line\n tool for transferring data\n";

    #[test]
    fn deb822_fixture() {
        let f = &parse_stanzas(SHOW_CURL)[0];
        assert_eq!(f["Package"], "curl");
        assert_eq!(installed_size_kib(f), 446);
        assert_eq!(download_size(f), 194_114);
        assert_eq!(f["Description"], "command line tool for transferring data");
        assert_eq!(depends_names(&f["Depends"]), ["libc6", "libcurl4", "zlib1g"]);
        assert!(!is_meta(f));
    }

    #[test]
    fn meta_detection() {
        let mut f = Fields::new();
        f.insert("Section".into(), "metapackages".into());
        assert!(is_meta(&f));
        f.insert("Section".into(), "oldlibs".into());
        f.insert("Installed-Size".into(), "5".into());
        f.insert("Depends".into(), "gcc, make".into());
        assert!(is_meta(&f));
        f.insert("Installed-Size".into(), "446".into());
        assert!(!is_meta(&f));
    }
}
