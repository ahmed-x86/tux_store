//! Settings → second package manager pages: the navigation cards and the
//! conditions that decide whether they appear, how they are marked and where
//! they lead.
//!
//! A card is a small rule list evaluated on this machine at run time: the
//! active primary backend and the install record of the target add-on. The
//! first matching rule wins, so the same entry can be hidden on one system,
//! shown on another, and marked "completed" (inert) on a third.

use tux_abi::backend::BackendKind;

/// One thing a rule can look at.
///
/// The vocabulary is intentionally wider than what today's entries use: new
/// cards can pick a backend or react to an install record without new code.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavCondition {
    /// Always matches.
    Always,
    /// The active primary package manager is this one. Arch's pacman and
    /// libalpm engines are the same family and match each other.
    Backend(BackendKind),
    /// The target add-on has a complete install record. The rule must name
    /// the add-on (`script`) so there is something to check.
    Completed,
    /// The target add-on has no complete install record.
    NotCompleted,
}

/// What a matching rule does.
#[derive(Debug, Clone, Copy)]
pub struct NavRule {
    pub when: NavCondition,
    /// `false` hides the card entirely.
    pub show: bool,
    /// Show the "Completed" badge and make the card inert. A completed entry
    /// never navigates, even when `script` is set.
    pub completed: bool,
    /// Id prefix of the shipped add-on to open. The backend-specific variant
    /// (`flatpak-setup-id-1`, `flatpak-setup-dnf-id-1`, …) is picked at run
    /// time. `None` means the card does not open anything.
    pub script: Option<&'static str>,
}

/// One card that can appear under a second manager's settings page.
pub struct NavEntrySpec {
    pub id: &'static str,
    /// Second manager id (`"flatpak"`), matching `UiSecondManager.id`.
    pub manager: &'static str,
    pub title: &'static str,
    /// Used when the target add-on cannot be read.
    pub subtitle: &'static str,
    pub rules: &'static [NavRule],
}

/// The add-on resolved for a [`NavRule::script`] prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavScript {
    pub id: String,
    pub description: String,
}

/// A spec evaluated for this machine: what the page should draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEntry {
    pub id: &'static str,
    pub manager: &'static str,
    pub title: String,
    pub subtitle: String,
    pub completed: bool,
    pub enabled: bool,
    /// Add-on id the card opens (`None` = no navigation).
    pub target: Option<String>,
}

/// The shipped entries. Adding a card here is enough: the page, the badge and
/// the click behaviour all follow the rules.
pub const ENTRIES: &[NavEntrySpec] = &[NavEntrySpec {
    id: "flatpak-setup",
    manager: "flatpak",
    title: "Set up Flatpak",
    subtitle: "Install Flatpak and add its app store.",
    rules: &[
        // No `Completed` rule on purpose for now: the entry must stay
        // clickable. A rule such as
        //   NavRule { when: NavCondition::Completed, show: true,
        //             completed: true, script: Some("flatpak-setup") }
        // would only draw the badge: completed entries never navigate.
        NavRule {
            when: NavCondition::Always,
            show: true,
            completed: false,
            script: Some("flatpak-setup"),
        },
    ],
}];

fn backend_matches(actual: BackendKind, wanted: BackendKind) -> bool {
    actual == wanted
        || matches!(
            (actual, wanted),
            (BackendKind::Pacman, BackendKind::Libalpm)
                | (BackendKind::Libalpm, BackendKind::Pacman)
        )
}

/// Evaluate one spec. `resolve` finds the shipped add-on for a prefix on a
/// backend, `completed` reads its install record.
pub fn evaluate(
    spec: &NavEntrySpec,
    backend: BackendKind,
    resolve: &dyn Fn(&str, BackendKind) -> Option<NavScript>,
    completed: &dyn Fn(&str) -> bool,
) -> Option<ResolvedEntry> {
    for rule in spec.rules {
        let target_script = rule.script.and_then(|prefix| resolve(prefix, backend));
        let target_done = target_script
            .as_ref()
            .is_some_and(|script| completed(&script.id));
        let matches = match rule.when {
            NavCondition::Always => true,
            NavCondition::Backend(kind) => backend_matches(backend, kind),
            NavCondition::Completed => target_done,
            NavCondition::NotCompleted => !target_done,
        };
        if !matches {
            continue;
        }
        // A rule that names an add-on but cannot find its backend variant has
        // nothing to open: keep the page honest and hide the card.
        if rule.script.is_some() && target_script.is_none() {
            return None;
        }
        if !rule.show {
            return None;
        }
        let completed = rule.completed || rule.when == NavCondition::Completed;
        let subtitle = target_script
            .as_ref()
            .map(|script| script.description.trim())
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| spec.subtitle.to_string());
        return Some(ResolvedEntry {
            id: spec.id,
            manager: spec.manager,
            title: spec.title.to_string(),
            subtitle,
            completed,
            enabled: !completed,
            target: target_script.map(|script| script.id),
        });
    }
    None
}

/// Resolve every shipped entry for the managers compiled into this build.
pub fn resolve_entries(backend: BackendKind, managers: &[String]) -> Vec<ResolvedEntry> {
    if !ENTRIES
        .iter()
        .any(|spec| managers.iter().any(|id| id.as_str() == spec.manager))
    {
        return Vec::new();
    }
    let scripts = tux_abi::script::load_all_for_cached(backend);
    let resolve = |prefix: &str, _kind: BackendKind| -> Option<NavScript> {
        let prefix_match = format!("{prefix}-");
        let mut found: Vec<&tux_abi::script::LoadedScript> = scripts
            .iter()
            .filter(|loaded| {
                loaded.script.id == prefix || loaded.script.id.starts_with(&prefix_match)
            })
            .collect();
        // Exact id first, then the shortest (most specific) variant.
        found.sort_by(|a, b| {
            let a_exact = a.script.id == prefix;
            let b_exact = b.script.id == prefix;
            b_exact
                .cmp(&a_exact)
                .then_with(|| a.script.id.len().cmp(&b.script.id.len()))
                .then_with(|| a.script.id.cmp(&b.script.id))
        });
        found.first().map(|loaded| NavScript {
            id: loaded.script.id.clone(),
            description: loaded.script.description.clone(),
        })
    };
    let completed = |id: &str| tux_abi::receipt::load(id).is_some_and(|record| record.complete);
    ENTRIES
        .iter()
        .filter(|spec| managers.iter().any(|id| id.as_str() == spec.manager))
        .filter_map(|spec| evaluate(spec, backend, &resolve, &completed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(rules: &'static [NavRule]) -> NavEntrySpec {
        NavEntrySpec {
            id: "flatpak-setup",
            manager: "flatpak",
            title: "Set up Flatpak",
            subtitle: "fallback",
            rules,
        }
    }

    fn script(id: &str) -> NavScript {
        NavScript {
            id: id.to_string(),
            description: format!("about {id}"),
        }
    }

    fn resolve_for_backend(_prefix: &str, kind: BackendKind) -> Option<NavScript> {
        Some(script(match kind {
            BackendKind::Apt => "flatpak-setup-apt-id-1",
            BackendKind::Dnf => "flatpak-setup-dnf-id-1",
            _ => "flatpak-setup-id-1",
        }))
    }

    #[test]
    fn backend_rule_picks_the_backend_variant() {
        static RULES: &[NavRule] = &[
            NavRule {
                when: NavCondition::Backend(BackendKind::Apt),
                show: true,
                completed: false,
                script: Some("flatpak-setup"),
            },
            NavRule {
                when: NavCondition::Always,
                show: true,
                completed: false,
                script: Some("flatpak-setup"),
            },
        ];
        let spec = spec(RULES);
        let never = |_: &str| false;
        let apt = evaluate(&spec, BackendKind::Apt, &resolve_for_backend, &never).unwrap();
        assert_eq!(apt.target.as_deref(), Some("flatpak-setup-apt-id-1"));
        let dnf = evaluate(&spec, BackendKind::Dnf, &resolve_for_backend, &never).unwrap();
        assert_eq!(dnf.target.as_deref(), Some("flatpak-setup-dnf-id-1"));
        let pacman = evaluate(&spec, BackendKind::Pacman, &resolve_for_backend, &never).unwrap();
        assert_eq!(pacman.target.as_deref(), Some("flatpak-setup-id-1"));
        // libalpm is the other Arch engine: the pacman family matches.
        let libalpm = evaluate(&spec, BackendKind::Libalpm, &resolve_for_backend, &never).unwrap();
        assert_eq!(libalpm.target.as_deref(), Some("flatpak-setup-id-1"));
    }

    #[test]
    fn completed_entry_is_marked_and_inert() {
        static RULES: &[NavRule] = &[
            NavRule {
                when: NavCondition::Completed,
                show: true,
                completed: true,
                script: Some("flatpak-setup"),
            },
            NavRule {
                when: NavCondition::Always,
                show: true,
                completed: false,
                script: Some("flatpak-setup"),
            },
        ];
        let spec = spec(RULES);
        let installed = |id: &str| id == "flatpak-setup-id-1";
        let entry = evaluate(&spec, BackendKind::Pacman, &resolve_for_backend, &installed).unwrap();
        assert!(entry.completed);
        assert!(!entry.enabled, "a completed entry never navigates");

        let not_installed = |_: &str| false;
        let entry =
            evaluate(&spec, BackendKind::Pacman, &resolve_for_backend, &not_installed).unwrap();
        assert!(!entry.completed);
        assert!(entry.enabled);
        assert_eq!(entry.target.as_deref(), Some("flatpak-setup-id-1"));
    }

    #[test]
    fn a_false_show_rule_hides_the_card() {
        static RULES: &[NavRule] = &[NavRule {
            when: NavCondition::Always,
            show: false,
            completed: false,
            script: Some("flatpak-setup"),
        }];
        let spec = spec(RULES);
        let never = |_: &str| false;
        assert!(evaluate(&spec, BackendKind::Pacman, &resolve_for_backend, &never).is_none());
    }

    #[test]
    fn missing_script_hides_the_card() {
        static RULES: &[NavRule] = &[NavRule {
            when: NavCondition::Always,
            show: true,
            completed: false,
            script: Some("flatpak-setup"),
        }];
        let spec = spec(RULES);
        let missing = |_: &str, _: BackendKind| None;
        let never = |_: &str| false;
        assert!(evaluate(&spec, BackendKind::Pacman, &missing, &never).is_none());
    }

    #[test]
    fn subtitle_comes_from_the_resolved_addon() {
        static RULES: &[NavRule] = &[NavRule {
            when: NavCondition::Always,
            show: true,
            completed: false,
            script: Some("flatpak-setup"),
        }];
        let spec = spec(RULES);
        let never = |_: &str| false;
        let entry = evaluate(&spec, BackendKind::Apt, &resolve_for_backend, &never).unwrap();
        assert_eq!(entry.subtitle, "about flatpak-setup-apt-id-1");
    }
}
