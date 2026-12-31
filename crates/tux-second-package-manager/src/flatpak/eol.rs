//! End-of-life (EOL) and replacement/rebase helpers for Flatpak refs.

use super::metadata::ParsedMetadata;
use tux_abi::second_package_manager::{SecondEolInfo, SecondPackageTarget, SecondUpdate};

/// Parse EOL and EOL-rebase markers from metadata or AppStream custom fields.
pub fn from_metadata(meta: &ParsedMetadata) -> Option<SecondEolInfo> {
    let message = meta.eol().map(str::trim).unwrap_or("");
    let rebase_to = meta
        .eol_rebase()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if message.is_empty() && rebase_to.is_none() {
        None
    } else {
        Some(SecondEolInfo {
            message: if message.is_empty() {
                "This Flatpak is end-of-life and no longer receives updates.".into()
            } else {
                message.to_string()
            },
            rebase_to,
        })
    }
}

/// Extract EOL info from `flatpak` `options` column (`eol=...,eol-rebase=...`) or CLI output.
pub fn from_options_str(options: &str) -> Option<SecondEolInfo> {
    let mut message = String::new();
    let mut rebase_to: Option<String> = None;

    for part in options.split(',') {
        let p = part.trim();
        if let Some(msg) = p.strip_prefix("eol=") {
            message = msg.trim().to_string();
        } else if let Some(rb) = p.strip_prefix("eol-rebase=") {
            let rb = rb.trim();
            if !rb.is_empty() {
                rebase_to = Some(rb.to_string());
            }
        }
    }
    if message.is_empty() && rebase_to.is_none() {
        None
    } else {
        Some(SecondEolInfo {
            message: if message.is_empty() {
                "This Flatpak is end-of-life.".into()
            } else {
                message
            },
            rebase_to,
        })
    }
}

/// Build a replacement [`SecondPackageTarget`] from an `eol-rebase` string
/// (either a bare app id like `org.new.App` or a full ref `app/org.new.App/x86_64/stable`).
pub fn replacement_target(
    old: &SecondPackageTarget,
    rebase_to: &str,
) -> SecondPackageTarget {
    let clean = rebase_to.trim();
    let parts: Vec<&str> = clean.split('/').collect();
    if parts.len() >= 4 {
        SecondPackageTarget {
            manager: old.manager.clone(),
            native_id: parts[1].to_string(),
            component_id: None,
            kind: old.kind,
            arch: (!parts[2].is_empty()).then(|| parts[2].to_string()),
            branch: (!parts[3].is_empty()).then(|| parts[3].to_string()),
            origin: old.origin.clone(),
            scope: old.scope.clone(),
        }
    } else {
        SecondPackageTarget {
            manager: old.manager.clone(),
            native_id: clean.to_string(),
            component_id: None,
            kind: old.kind,
            arch: old.arch.clone(),
            branch: old.branch.clone(),
            origin: old.origin.clone(),
            scope: old.scope.clone(),
        }
    }
}

/// Sort updates so EOL refs appear first (DOCS/FLATPAK.md 4.7).
pub fn sort_eol_first(updates: &mut [SecondUpdate]) {
    updates.sort_by(|a, b| {
        let a_eol = a.eol.is_some();
        let b_eol = b.eol.is_some();
        b_eol.cmp(&a_eol).then_with(|| a.name.cmp(&b.name))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flatpak::metadata::parse_ini;

    #[test]
    fn parses_eol_and_rebase_from_metadata_and_options() {
        let meta = parse_ini("[Application]\neol=Unmaintained\neol-rebase=org.new.App\n");
        let eol = from_metadata(&meta).unwrap();
        assert_eq!(eol.message, "Unmaintained");
        assert_eq!(eol.rebase_to.as_deref(), Some("org.new.App"));

        let opt_eol = from_options_str("current,eol-rebase=app/org.new.App/x86_64/stable").unwrap();
        assert_eq!(
            opt_eol.rebase_to.as_deref(),
            Some("app/org.new.App/x86_64/stable")
        );

        let old = SecondPackageTarget {
            manager: "flatpak".into(),
            native_id: "org.old.App".into(),
            ..Default::default()
        };
        let repl = replacement_target(&old, opt_eol.rebase_to.as_deref().unwrap());
        assert_eq!(repl.native_id, "org.new.App");
        assert_eq!(repl.arch.as_deref(), Some("x86_64"));
        assert_eq!(repl.branch.as_deref(), Some("stable"));
    }
}
