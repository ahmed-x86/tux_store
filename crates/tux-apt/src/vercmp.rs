//! Debian version comparison (`epoch:upstream-revision`), ported from dpkg's
//! algorithm. `~` sorts before everything, including the end of the string.

use std::cmp::Ordering;

pub fn vercmp(a: &str, b: &str) -> Ordering {
    let (ea, ua, ra) = split(a);
    let (eb, ub, rb) = split(b);
    cmp_epoch(ea, eb)
        .then_with(|| cmp_part(ua, ub))
        .then_with(|| cmp_part(ra.unwrap_or(""), rb.unwrap_or("")))
}

fn split(v: &str) -> (&str, &str, Option<&str>) {
    let (epoch, rest) = match v.split_once(':') {
        Some((e, r)) if e.bytes().all(|b| b.is_ascii_digit()) && !e.is_empty() => (e, r),
        _ => ("0", v),
    };
    match rest.rsplit_once('-') {
        Some((u, r)) => (epoch, u, Some(r)),
        None => (epoch, rest, None),
    }
}

fn cmp_epoch(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn rank(c: Option<u8>) -> i32 {
    match c {
        None => 0,
        Some(b'~') => -1,
        Some(c) if c.is_ascii_alphabetic() => c as i32,
        Some(c) => c as i32 + 256,
    }
}

fn cmp_part(a: &str, b: &str) -> Ordering {
    let aa = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);
    loop {
        let ca = aa.get(i).copied();
        let cb = bb.get(j).copied();
        // Numeric runs compare by value, ignoring leading zeros.
        if ca.is_some_and(|c| c.is_ascii_digit()) && cb.is_some_and(|c| c.is_ascii_digit()) {
            let mut ie = i;
            let mut je = j;
            while aa.get(ie).is_some_and(u8::is_ascii_digit) {
                ie += 1;
            }
            while bb.get(je).is_some_and(u8::is_ascii_digit) {
                je += 1;
            }
            let da = &aa[i..ie];
            let db = &bb[j..je];
            let da_t = da.iter().skip_while(|x| **x == b'0').copied().collect::<Vec<_>>();
            let db_t = db.iter().skip_while(|x| **x == b'0').copied().collect::<Vec<_>>();
            let c = da_t.len().cmp(&db_t.len()).then_with(|| da_t.cmp(&db_t));
            if c != Ordering::Equal {
                return c;
            }
            i = ie;
            j = je;
            continue;
        }
        let c = rank(ca).cmp(&rank(cb));
        if c != Ordering::Equal {
            return c;
        }
        if ca.is_none() && cb.is_none() {
            return Ordering::Equal;
        }
        i += usize::from(ca.is_some());
        j += usize::from(cb.is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(a: &str, b: &str) -> i32 {
        match vercmp(a, b) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        }
    }
    #[test]
    fn debian_rules() {
        assert_eq!(c("1.0~rc1", "1.0"), -1);
        assert_eq!(c("1.0", "1.0-1"), -1);
        assert_eq!(c("1.0-1", "1.0-2"), -1);
        assert_eq!(c("1:1.0", "2.0"), 1);
        assert_eq!(c("1.0+b1", "1.0"), 1);
        assert_eq!(c("7.81.0-1ubuntu1.30", "7.81.0-1ubuntu1.29"), 1);
        assert_eq!(c("1.0", "1.0"), 0);
        assert_eq!(c("1.02", "1.2"), 0);
    }
}
