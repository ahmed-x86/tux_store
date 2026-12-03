//! Pure-Rust port of rpm's `rpmvercmp` (epoch, version and release).
//!
//! The algorithm is the one in `rpmio/rpmvercmp.c`: non-alphanumerics are
//! separators, numeric runs compare by value, alphabetic runs compare
//! lexicographically, `~` sorts before *everything* (including the end of the
//! string) and `^` sorts after the end of the string but before any following
//! segment. No `librpm` is linked, exactly like `tux_pacman::vercmp` for
//! pacman's `alpm_pkg_vercmp`.

use std::cmp::Ordering;

/// Compare two full RPM versions (`epoch:version-release`).
pub fn rpmvercmp(a: &str, b: &str) -> Ordering {
    let (ea, ra) = split_epoch(a);
    let (eb, rb) = split_epoch(b);
    cmp_epoch(ea, eb).then_with(|| cmp_segments(ra, rb))
}

/// Alias used by the search/install dispatch, matching `tux-pacman::vercmp`.
pub fn vercmp_cmp(a: &str, b: &str) -> Ordering {
    rpmvercmp(a, b)
}

/// Split `epoch:rest`. A missing or non-numeric epoch means `0`, which is what
/// rpm itself assumes for packages that never set an epoch.
fn split_epoch(v: &str) -> (&str, &str) {
    match v.split_once(':') {
        Some((e, rest)) if e.eq_ignore_ascii_case("none") || e == "(none)" || e.is_empty() => {
            ("0", rest)
        }
        Some((e, rest)) if e.bytes().all(|b| b.is_ascii_digit()) => (e, rest),
        _ => ("0", v),
    }
}

fn cmp_epoch(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn cmp_segments(a: &str, b: &str) -> Ordering {
    let aa = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);

    loop {
        // Skip separators, but never skip `~` or `^`: they are significant.
        while i < aa.len() && !aa[i].is_ascii_alphanumeric() && aa[i] != b'~' && aa[i] != b'^' {
            i += 1;
        }
        while j < bb.len() && !bb[j].is_ascii_alphanumeric() && bb[j] != b'~' && bb[j] != b'^' {
            j += 1;
        }

        let ca = aa.get(i).copied();
        let cb = bb.get(j).copied();

        if ca == Some(b'~') || cb == Some(b'~') {
            if ca != Some(b'~') {
                return Ordering::Greater;
            }
            if cb != Some(b'~') {
                return Ordering::Less;
            }
            i += 1;
            j += 1;
            continue;
        }

        if ca == Some(b'^') || cb == Some(b'^') {
            if ca.is_none() {
                return Ordering::Less;
            }
            if cb.is_none() {
                return Ordering::Greater;
            }
            if ca != Some(b'^') {
                return Ordering::Greater;
            }
            if cb != Some(b'^') {
                return Ordering::Less;
            }
            i += 1;
            j += 1;
            continue;
        }

        let (Some(ca), Some(cb)) = (ca, cb) else {
            break;
        };

        if ca.is_ascii_digit() != cb.is_ascii_digit() {
            // Numeric segments are newer than alphabetic ones.
            return if ca.is_ascii_digit() {
                Ordering::Greater
            } else {
                Ordering::Less
            };
        }

        if ca.is_ascii_digit() {
            let (na, ni) = numeric_run(aa, i);
            let (nb, nj) = numeric_run(bb, j);
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
            i = ni;
            j = nj;
        } else {
            let (sa, ni) = alpha_run(aa, i);
            let (sb, nj) = alpha_run(bb, j);
            let ord = sa.cmp(sb);
            if ord != Ordering::Equal {
                return ord;
            }
            i = ni;
            j = nj;
        }
    }

    match (i >= aa.len(), j >= bb.len()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => Ordering::Equal,
    }
}

/// A numeric run without leading zeros, plus the index after the run.
fn numeric_run(s: &[u8], start: usize) -> (&[u8], usize) {
    let mut end = start;
    while end < s.len() && s[end].is_ascii_digit() {
        end += 1;
    }
    let mut first = start;
    while first < end && s[first] == b'0' {
        first += 1;
    }
    (&s[first..end], end)
}

/// An alphabetic run, plus the index after the run.
fn alpha_run(s: &[u8], start: usize) -> (&[u8], usize) {
    let mut end = start;
    while end < s.len() && s[end].is_ascii_alphabetic() {
        end += 1;
    }
    (&s[start..end], end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(a: &str, b: &str) -> i32 {
        match rpmvercmp(a, b) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        }
    }

    #[test]
    fn numeric_and_alpha_segments() {
        assert_eq!(c("1.0", "1.0"), 0);
        assert_eq!(c("1.0", "1.1"), -1);
        assert_eq!(c("1.10", "1.9"), 1);
        assert_eq!(c("1.0a", "1.0"), 1);
        assert_eq!(c("1.0a", "1.0b"), -1);
        assert_eq!(c("1.02", "1.2"), 0);
        assert_eq!(c("2.0", "1.99"), 1);
    }

    #[test]
    fn release_is_compared_too() {
        assert_eq!(c("1.0-1", "1.0-2"), -1);
        assert_eq!(c("1.0-10", "1.0-2"), 1);
        assert_eq!(c("1.0-1.fc38", "1.0-1.fc39"), -1);
        assert_eq!(c("1.0-1", "1.0"), 1);
    }

    #[test]
    fn epochs_win_before_everything() {
        assert_eq!(c("1:1.0", "2.0"), 1);
        assert_eq!(c("2:1.0", "1:9.9"), 1);
        assert_eq!(c("0:1.0", "1.0"), 0);
        assert_eq!(c("1.0", "0:1.0"), 0);
        assert_eq!(c("(none):1.0-1", "1.0-1"), 0);
        assert_eq!(c("None:1.0-1", "0:1.0-1"), 0);
    }

    #[test]
    fn tilde_sorts_before_everything() {
        assert_eq!(c("1.0~rc1", "1.0"), -1);
        assert_eq!(c("1.0~rc1", "1.0~rc2"), -1);
        assert_eq!(c("1.0~rc1", "1.0~rc1"), 0);
        assert_eq!(c("1.0~", "1.0"), -1);
        assert_eq!(c("1.0~rc1", "1.0.1"), -1);
    }

    #[test]
    fn caret_sorts_after_base_but_before_next_segment() {
        assert_eq!(c("1.0^", "1.0"), 1);
        assert_eq!(c("1.0^git1", "1.0"), 1);
        assert_eq!(c("1.0^git1", "1.0.1"), -1);
        assert_eq!(c("1.0^git1", "1.0^git2"), -1);
        assert_eq!(c("1.0^git1", "1.0~rc1"), 1);
    }
}
