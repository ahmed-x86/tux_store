//! Parser for `pacman -Si/-Qi` output (one parser for every call site).

use std::collections::HashMap;

pub type InfoBlock = HashMap<String, String>;

/// Split `pacman -Si a b c` output into one key→value map per package.
/// Wrapped continuation lines (indented) are joined with a space.
pub fn parse_info(text: &str) -> Vec<InfoBlock> {
    let mut blocks = Vec::new();
    let mut cur = InfoBlock::new();
    let mut key = String::new();

    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                blocks.push(std::mem::take(&mut cur));
            }
            key.clear();
            continue;
        }
        if line.starts_with(' ') {
            if let Some(v) = cur.get_mut(&key) {
                v.push(' ');
                v.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            key = k.trim().to_string();
            cur.insert(key.clone(), v.trim().to_string());
        }
    }
    if !cur.is_empty() {
        blocks.push(cur);
    }
    blocks
}

/// Direct `Depends On` names without version constraints.
///
/// `pacman -Si` writes e.g. `glibc>=2.27  libasan  gcc`. Only the first level
/// is wanted for a meta package's member list, and constraints such as `>=`
/// are not package names. `"None"` (pacman's placeholder) gives an empty list.
pub fn direct_dep_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split_whitespace() {
        let name = word.split(['<', '>', '=']).next().unwrap_or("").trim();
        if name.is_empty() || name == "None" || out.iter().any(|n: &String| n == name) {
            continue;
        }
        out.push(name.to_string());
    }
    out
}

/// A dependency-only package: no files of its own (0 byte installed size) but
/// at least one direct dependency. The `-meta` suffix is deliberately *not*
/// required: `base` and `base-devel` are meta packages too.
pub fn is_meta_from_parts(installed_size: u64, depends: &str) -> bool {
    installed_size == 0 && !direct_dep_names(depends).is_empty()
}

/// Same rule, applied to one `pacman -Si` info block.
pub fn is_meta(info: &InfoBlock) -> bool {
    let size = info.get("Installed Size").map(String::as_str).unwrap_or("");
    let depends = info.get("Depends On").map(String::as_str).unwrap_or("");
    is_meta_from_parts(parse_size(size), depends)
}

/// `"12.34 MiB"` → bytes. Unknown/missing unit means bytes.
pub fn parse_size(s: &str) -> u64 {
    let mut it = s.split_whitespace();
    let Some(num) = it.next().and_then(|n| n.parse::<f64>().ok()) else {
        return 0;
    };
    let mult = match it.next().map(str::to_ascii_lowercase).as_deref() {
        Some("kib") => 1024.0,
        Some("mib") => 1024.0 * 1024.0,
        Some("gib") => 1024.0 * 1024.0 * 1024.0,
        Some("tib") => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (num * mult).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks() {
        let text = "Repository      : extra\nName            : vlc\nVersion         : 3.0-1\nDescription     : A player:\n                  with wrap\n\nName            : mpv\nInstalled Size  : 2.50 MiB\n";
        let b = parse_info(text);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0]["Name"], "vlc");
        assert_eq!(b[0]["Description"], "A player: with wrap");
        assert_eq!(parse_size(&b[1]["Installed Size"]), 2_621_440);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("1.00 KiB"), 1024);
        assert_eq!(parse_size("512 B"), 512);
        assert_eq!(parse_size("junk"), 0);
    }

    /// Real `pacman -Si base-devel` output (trimmed to the relevant lines).
    const BASE_DEVEL_SI: &str = "Repository      : core\n\
Name            : base-devel\n\
Version         : 1-2\n\
Description     : Basic tools to build Arch Linux packages\n\
Architecture    : any\n\
Depends On      : archlinux-keyring  autoconf  automake  binutils  bison  debugedit  fakeroot  file  findutils  flex  gawk  gcc  gettext  grep  groff  gzip  libtool  m4  make  pacman  patch  pkgconf  sed  sudo  texinfo  which\n\
Optional Deps   : None\n\
Download Size   : 2.05 KiB\n\
Installed Size  : 0.00 KiB\n";

    const FIREFOX_SI: &str = "Repository      : extra\n\
Name            : firefox\n\
Version         : 161.0-1\n\
Depends On      : alsa-lib  glibc  gtk3  nss\n\
Download Size   : 87.68 MiB\n\
Installed Size  : 307.12 MiB\n";

    #[test]
    fn detects_meta_packages_without_false_positives() {
        let base = &parse_info(BASE_DEVEL_SI)[0];
        assert!(is_meta(base));
        assert_eq!(direct_dep_names(&base["Depends On"]).len(), 26);
        let firefox = &parse_info(FIREFOX_SI)[0];
        assert!(!is_meta(firefox));
        // A small zero-size package with no dependencies is not a meta package.
        assert!(!is_meta_from_parts(0, "None"));
        assert!(is_meta_from_parts(0, "gcc  make>=4.0"));
    }

    #[test]
    fn cleans_version_constraints_and_duplicates() {
        assert_eq!(
            direct_dep_names("glibc>=2.27  libasan  gcc=12  libasan  gcc>3  a<=1  None"),
            ["glibc", "libasan", "gcc", "a"]
        );
        assert_eq!(direct_dep_names("None"), Vec::<String>::new());
    }
}
