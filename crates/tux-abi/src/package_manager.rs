//! Package-manager metadata shared by every data file that declares where it
//! applies (scripts, Home shelves, hidden packages, screenshots, icons,
//! add-on categories, …).
//!
//! A field may be one string or a list of 1..=3 values. `any` stands alone.
//! A missing field means `pacman`, so files written before this metadata
//! existed keep working unchanged.

use crate::backend::BackendKind;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    Pacman,
    Apt,
    Dnf,
    Any,
}

impl PackageManager {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Apt => "apt",
            Self::Dnf => "dnf",
            Self::Any => "any",
        }
    }

    /// `libalpm` is Arch's other engine, so `pacman` covers both.
    pub fn supports(self, kind: BackendKind) -> bool {
        match self {
            Self::Any => true,
            Self::Pacman => matches!(kind, BackendKind::Pacman | BackendKind::Libalpm),
            Self::Apt => kind == BackendKind::Apt,
            Self::Dnf => kind == BackendKind::Dnf,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PackageManagers(Vec<PackageManager>);

impl Default for PackageManagers {
    fn default() -> Self {
        Self(vec![PackageManager::Pacman])
    }
}

impl<'de> Deserialize<'de> for PackageManagers {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            One(PackageManager),
            Many(Vec<PackageManager>),
        }
        Ok(Self(match Repr::deserialize(deserializer)? {
            Repr::One(m) => vec![m],
            Repr::Many(v) => v,
        }))
    }
}

impl PackageManagers {
    pub fn new(values: Vec<PackageManager>) -> Self {
        Self(values)
    }

    pub fn as_slice(&self) -> &[PackageManager] {
        &self.0
    }

    pub fn supports(&self, kind: BackendKind) -> bool {
        self.0.iter().any(|m| m.supports(kind))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.0.is_empty() || self.0.len() > 3 {
            return Err("package_manager needs 1..=3 managers".into());
        }
        let mut seen = HashSet::new();
        for m in &self.0 {
            if !seen.insert(*m) {
                return Err(format!("package_manager lists {:?} twice", m.key()));
            }
        }
        if self.0.contains(&PackageManager::Any) && self.0.len() != 1 {
            return Err("package_manager \"any\" cannot be combined with other managers".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_pacman_and_filters() {
        let m = PackageManagers::default();
        assert!(m.supports(BackendKind::Pacman));
        assert!(m.supports(BackendKind::Libalpm));
        assert!(!m.supports(BackendKind::Apt));
        let any: PackageManagers = serde_json::from_str(r#""any""#).unwrap();
        assert!(any.supports(BackendKind::Apt));
        assert!(any.supports(BackendKind::None));
        let both: PackageManagers = serde_json::from_str(r#"["pacman","apt"]"#).unwrap();
        both.validate().unwrap();
        assert!(both.supports(BackendKind::Apt));
        assert!(both.supports(BackendKind::Pacman));
        assert!(!both.supports(BackendKind::Dnf));
    }

    #[test]
    fn rejects_bad_lists() {
        for json in [r#"[]"#, r#"["pacman","pacman"]"#, r#"["any","apt"]"#] {
            let m: PackageManagers = serde_json::from_str(json).unwrap();
            assert!(m.validate().is_err(), "{json}");
        }
        assert!(serde_json::from_str::<PackageManagers>(r#""brew""#).is_err());
    }
}
