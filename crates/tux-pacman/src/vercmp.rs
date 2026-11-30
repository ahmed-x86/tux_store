//! Pure-Rust port of pacman's `alpm_pkg_vercmp` (lib/libalpm/version.c).
//!
//! The Direct engine only needs version comparison for the downgrade
//! detector. Keeping it here means `tux-pacman` — and therefore every module
//! and the host — never has to link `libalpm`.

use std::cmp::Ordering;

/// Compare two `[epoch:]version[-release]` strings exactly like pacman.
pub fn vercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (ep1, ver1, rel1) = parse_evr(a);
    let (ep2, ver2, rel2) = parse_evr(b);
    let c = rpmvercmp(ep1.as_bytes(), ep2.as_bytes());
    if c != Ordering::Equal {
        return c;
    }
    let c = rpmvercmp(ver1.as_bytes(), ver2.as_bytes());
    if c != Ordering::Equal {
        return c;
    }
    // pacman only compares the release when *both* versions have one.
    match (rel1, rel2) {
        (Some(r1), Some(r2)) => rpmvercmp(r1.as_bytes(), r2.as_bytes()),
        _ => Ordering::Equal,
    }
}

/// `[epoch:]version[-release]` → owned strings, mirroring `parseEVR`.
fn parse_evr(evr: &str) -> (String, String, Option<String>) {
    let digits = evr.bytes().take_while(|b| b.is_ascii_digit()).count();
    let tail = &evr[digits..];
    // `se = strrchr(s, '-')` is computed before the epoch is stripped, and
    // `s` still includes every digit of a possible epoch.
    let dash = tail.rfind('-');
    let has_epoch = tail.starts_with(':');
    let epoch = if has_epoch && digits > 0 { &evr[..digits] } else { "0" };
    let version_start = if has_epoch { digits + 1 } else { 0 };
    let version_end = dash.map(|i| digits + i).unwrap_or(evr.len());
    let version = if version_start <= version_end {
        evr[version_start..version_end].to_string()
    } else {
        String::new()
    };
    let release = dash.map(|i| evr[digits + i + 1..].to_string());
    (epoch.to_string(), version, release)
}

/// The `rpmvercmp` loop from pacman's version.c.
fn rpmvercmp(a: &[u8], b: &[u8]) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (mut one, mut two) = (0usize, 0usize);
    let (mut ptr1, mut ptr2) = (0usize, 0usize);

    loop {
        // The loop condition itself checks both pointers before skipping
        // separators — that detail decides e.g. `1.0a` < `1.0`.
        if one >= a.len() || two >= b.len() {
            break;
        }
        while one < a.len() && !a[one].is_ascii_alphanumeric() {
            one += 1;
        }
        while two < b.len() && !b[two].is_ascii_alphanumeric() {
            two += 1;
        }
        if one >= a.len() || two >= b.len() {
            break;
        }
        if (one - ptr1) != (two - ptr2) {
            return if one - ptr1 < two - ptr2 { Ordering::Less } else { Ordering::Greater };
        }
        ptr1 = one;
        ptr2 = two;

        let isnum = a[ptr1].is_ascii_digit();
        let (mut e1, mut e2) = (ptr1, ptr2);
        if isnum {
            while e1 < a.len() && a[e1].is_ascii_digit() {
                e1 += 1;
            }
            while e2 < b.len() && b[e2].is_ascii_digit() {
                e2 += 1;
            }
        } else {
            while e1 < a.len() && a[e1].is_ascii_alphabetic() {
                e1 += 1;
            }
            while e2 < b.len() && b[e2].is_ascii_alphabetic() {
                e2 += 1;
            }
        }
        if e1 == ptr1 {
            return Ordering::Less; // arbitrary, as in pacman
        }
        if e2 == ptr2 {
            return if isnum { Ordering::Greater } else { Ordering::Less };
        }
        if isnum {
            while one < e1 && a[one] == b'0' {
                one += 1;
            }
            while two < e2 && b[two] == b'0' {
                two += 1;
            }
            if e1 - one > e2 - two {
                return Ordering::Greater;
            }
            if e2 - two > e1 - one {
                return Ordering::Less;
            }
        }
        match a[one..e1].cmp(&b[two..e2]) {
            Ordering::Equal => {}
            unequal => return unequal,
        }
        one = e1;
        two = e2;
    }

    if one >= a.len() && two >= b.len() {
        return Ordering::Equal;
    }
    // Final showdown: a remaining alpha segment is older; a remaining digit
    // segment is newer; `~` is just a separator and makes the side that has
    // more segments newer.
    if (one >= a.len() && !b.get(two).is_some_and(u8::is_ascii_alphabetic))
        || a.get(one).is_some_and(u8::is_ascii_alphabetic)
    {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmp(a: &str, b: &str) -> i32 {
        match vercmp(a, b) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        }
    }

    #[test]
    fn epochs_pkgrel_and_plain_versions() {
        assert_eq!(cmp("1.0", "1.0"), 0);
        assert_eq!(cmp("1.0", "1.0.0"), -1);
        assert_eq!(cmp("1.0", "1.1"), -1);
        assert_eq!(cmp("1.0-1", "1.0-2"), -1);
        assert_eq!(cmp("1.0", "1.0-1"), 0); // release compared only if both have one
        assert_eq!(cmp("2:1.0-1", "1:2.0-1"), 1);
        assert_eq!(cmp("1:1.0", "1.0"), 1);
        assert_eq!(cmp("0:1.0", "1.0"), 0);
        assert_eq!(cmp("20250101-1", "20250102-1"), -1);
    }

    #[test]
    fn letters_digits_and_tilde() {
        assert_eq!(cmp("1.0a", "1.0"), -1);
        assert_eq!(cmp("1.0", "1.0a"), 1);
        assert_eq!(cmp("1.0a", "1.0b"), -1);
        assert_eq!(cmp("a", "1"), -1);
        assert_eq!(cmp("1", "a"), 1);
        assert_eq!(cmp("1.0~rc1", "1.0"), 1);
        assert_eq!(cmp("1.0~rc1", "1.0~rc2"), -1);
        assert_eq!(cmp("1.0_1", "1.0-1"), 1);
        assert_eq!(cmp("1.0.1", "1.0_1"), 0);
    }

    #[test]
    fn leading_zeros_do_not_change_value() {
        assert_eq!(cmp("1.000", "1.0"), 0);
        assert_eq!(cmp("1.02", "1.2"), 0);
        assert_eq!(cmp("1.10", "1.9"), 1);
    }
}
