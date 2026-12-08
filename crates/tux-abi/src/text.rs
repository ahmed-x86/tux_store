//! Text helpers shared by several modules.

/// `1536` → `"1.50 KiB"`.
pub fn format_size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.2} KiB", b / K)
    } else if b < K * K * K {
        format!("{:.2} MiB", b / (K * K))
    } else {
        format!("{:.2} GiB", b / (K * K * K))
    }
}

/// `"libreoffice-fresh"` → `"Libreoffice Fresh"`.
pub fn prettify_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for part in raw.split('-').filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Fold Arabic letter variations to their base forms so that a query typed in
/// one style still matches text written in another.
///
/// * `ا` `أ` `إ` `آ` `ٱ` → `ا`
/// * `ي` `ى` → `ي`
/// * `ة` `ه` → `ه`
///
/// Everything else (including Latin text, digits and diacritics) is unchanged.
/// The caller is responsible for case folding and whitespace/punctuation rules.
pub fn normalize_arabic(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            other => other,
        })
        .collect()
}

/// Does `text` contain Arabic-script characters? Used by search to decide
/// whether a description fallback is worth trying (`pacman -Ss` already
/// searched descriptions, but the store normally ranks names only).
pub fn contains_arabic(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c,
            '\u{0600}'..='\u{06FF}'   // Arabic
            | '\u{0750}'..='\u{077F}' // Arabic Supplement
            | '\u{08A0}'..='\u{08FF}' // Arabic Extended-A
            | '\u{FB50}'..='\u{FDFF}' // Arabic Presentation Forms-A
            | '\u{FE70}'..='\u{FEFF}' // Arabic Presentation Forms-B
        )
    })
}

/// Strict allow-list for package names. Names end up in command lines (some
/// run as root) and in cache file names, so anything unusual is rejected.
pub fn is_valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with(|c| c == '-' || c == '.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'_' | b'+' | b'-'))
}

/// Accept only local Arch package archive names (`name.pkg.tar.zst|xz|gz|bz2`).
/// The path itself is checked separately (absolute, existing regular file).
pub fn is_local_package_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().any(|c| c.is_control() || c == '/' || c == '\\')
        && [".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz", ".pkg.tar.bz2"]
            .iter()
            .any(|ext| name.strip_suffix(ext).is_some_and(|stem| !stem.is_empty()))
}

/// Quote one word for `sh -c` (`it's` → `'it'\\''s'`).
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Percent-encode a package name or query token for web URLs (RFC 3986 unreserved set).
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Is `latest` a newer version than `installed`?
///
/// Versions are compared component by component: runs of digits numerically
/// (`1.0.9` < `1.0.10`), runs of letters case-insensitively, and a numeric
/// component counts as newer than an alphabetic one. Separators (`.`, `-`,
/// `_`, `+`, `~`, spaces…) separate components and are otherwise ignored, so
/// `v1.2.0` equals `1.2.0`, `1.2` equals `1.2.0`, and `1.2.0-1` is newer than
/// `1.2.0`. A missing component counts as zero. When neither side contains a
/// digit, alphabetic components are compared as text. An empty string is
/// never newer.
pub fn is_newer_version(installed: &str, latest: &str) -> bool {
    #[derive(PartialEq, Eq)]
    enum Part {
        Num(String),
        Text(String),
    }

    fn strip_v(s: &str) -> &str {
        s.trim()
            .strip_prefix(|c| c == 'v' || c == 'V')
            .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            .unwrap_or_else(|| s.trim())
    }

    fn parts(s: &str) -> Vec<Part> {
        let mut out = Vec::new();
        let mut it = s.chars().peekable();
        while let Some(&c) = it.peek() {
            if c.is_ascii_digit() {
                let mut n = String::new();
                while let Some(&d) = it.peek().filter(|d| d.is_ascii_digit()) {
                    n.push(d);
                    it.next();
                }
                out.push(Part::Num(n));
            } else if c.is_ascii_alphabetic() {
                let mut t = String::new();
                while let Some(&a) = it.peek().filter(|a| a.is_ascii_alphabetic()) {
                    t.push(a.to_ascii_lowercase());
                    it.next();
                }
                out.push(Part::Text(t));
            } else {
                it.next();
            }
        }
        out
    }

    fn cmp_part(a: &Part, b: &Part) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (a, b) {
            (Part::Num(a), Part::Num(b)) => {
                let a = a.trim_start_matches('0');
                let b = b.trim_start_matches('0');
                a.len().cmp(&b.len()).then_with(|| a.cmp(b))
            }
            (Part::Text(a), Part::Text(b)) => a.cmp(b),
            // A number is newer than a word ("1.0.1" > "1.0-rc").
            (Part::Num(_), Part::Text(_)) => Ordering::Greater,
            (Part::Text(_), Part::Num(_)) => Ordering::Less,
        }
    }

    let installed = installed.trim();
    let latest = latest.trim();
    if installed.is_empty() || latest.is_empty() || installed.eq_ignore_ascii_case(latest) {
        return false;
    }
    let a = parts(strip_v(installed));
    let b = parts(strip_v(latest));
    if a.is_empty() || b.is_empty() {
        // No digits at all: fall back to a plain text comparison.
        return latest.to_lowercase() > installed.to_lowercase();
    }
    let mut i = 0;
    while i < a.len() && i < b.len() {
        match cmp_part(&a[i], &b[i]) {
            std::cmp::Ordering::Equal => i += 1,
            std::cmp::Ordering::Less => return true,
            std::cmp::Ordering::Greater => return false,
        }
    }
    // One side ended: trailing zero components do not make a version newer.
    let rest = if i < a.len() { &a[i..] } else { &b[i..] };
    let rest_is_new = rest.iter().any(|p| match p {
        Part::Num(n) => n.bytes().any(|b| b != b'0'),
        Part::Text(t) => !t.is_empty(),
    });
    rest_is_new && i < b.len()
}

/// Remove ANSI escape sequences (`ESC [ ... final-byte`) from terminal output.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for n in it.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(format_size(12), "12 B");
        assert_eq!(format_size(1536), "1.50 KiB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.00 MiB");
    }

    #[test]
    fn pretty() {
        assert_eq!(prettify_name("libreoffice-fresh"), "Libreoffice Fresh");
    }

    #[test]
    fn names() {
        assert!(is_valid_package_name("gtk+"));
        assert!(is_valid_package_name("lib32-mesa"));
        assert!(!is_valid_package_name("-Rns"));
        assert!(!is_valid_package_name("a b"));
        assert!(!is_valid_package_name("../x"));
    }

    #[test]
    fn local_package_files() {
        assert!(is_local_package_file_name("vlc-3.0-1-x86_64.pkg.tar.zst"));
        assert!(is_local_package_file_name("a.pkg.tar.xz"));
        assert!(!is_local_package_file_name("a.pkg.tar"));
        assert!(!is_local_package_file_name("../a.pkg.tar.gz"));
        assert!(!is_local_package_file_name("a.pkg.tar.gz\nrm -rf /"));
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn ansi() {
        assert_eq!(strip_ansi("\u{1b}[1mhi\u{1b}[0m"), "hi");
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("1.0.9", "1.0.10"));
        assert!(is_newer_version("v1.2.3", "1.3"));
        assert!(is_newer_version("1.2", "v1.2.1"));
        assert!(is_newer_version("2024.09", "2024.10"));
        assert!(is_newer_version("1.0.1-1", "1.0.2"));
        assert!(is_newer_version("unknown", "2.0"));
        assert!(!is_newer_version("1.0.1", "1.0.0"));
        assert!(!is_newer_version("1.0", "1.0.0"));
        assert!(!is_newer_version("1.0.1-1", "1.0.1"));
        assert!(!is_newer_version("2.0", "unknown"));
        assert!(!is_newer_version("", "2.0"));
        assert!(!is_newer_version("1.0", ""));
        assert!(!is_newer_version("unknown", "UNKNOWN"));
        assert!(!is_newer_version("1.0-rc1", "1.0"));
    }

    #[test]
    fn arabic_normalization_folds_letter_variants() {
        assert_eq!(normalize_arabic("أحمد"), "احمد");
        assert_eq!(normalize_arabic("إسلام"), "اسلام");
        assert_eq!(normalize_arabic("آية"), "ايه");
        assert_eq!(normalize_arabic("ٱلله"), "الله");
        assert_eq!(normalize_arabic("على"), "علي");
        assert_eq!(normalize_arabic("مدرسة"), "مدرسه");
    }

    #[test]
    fn arabic_detection_ignores_latin_text() {
        assert!(contains_arabic("أحمد"));
        assert!(!contains_arabic("firefox"));
    }
}
