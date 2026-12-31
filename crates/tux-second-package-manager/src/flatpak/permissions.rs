//! Flatpak sandbox permission classification, risk tiers, absence rows,
//! malformed reporting, and update permission diffs (DOCS/FLATPAK.md 4.6).

use super::metadata::ParsedMetadata;
use std::collections::{BTreeMap, BTreeSet};
use tux_abi::second_package_manager::{
    SecondPermissionDetail, SecondPermissionDiffItem, SecondPermissionDiffKind,
    SecondPermissionRisk, SecondPermissionRow, SecondPermissionState,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Token {
    group_id: &'static str,
    raw: String,
    explanation: String,
    risk: SecondPermissionRisk,
    granted: bool,
}

pub fn build_permissions(meta: &ParsedMetadata) -> (Vec<SecondPermissionRow>, usize) {
    let tokens = extract_tokens(meta);
    let mut grouped: BTreeMap<&'static str, Vec<Token>> = BTreeMap::new();

    for t in &tokens {
        grouped.entry(t.group_id).or_default().push(t.clone());
    }

    let mut rows = Vec::new();
    let group_order = [
        ("filesystem", "Filesystem access"),
        ("devices", "Device access"),
        ("network", "Network access"),
        ("display_audio", "Display & system sockets"),
        ("session_bus", "Session bus access"),
        ("system_bus", "System bus access"),
        ("sandbox_features", "Sandbox features"),
        ("environment", "Environment variables"),
        ("other", "Other metadata permissions"),
    ];

    let mut has_network = false;
    let mut has_devices = false;
    let mut has_host_or_home_fs = false;

    for t in &tokens {
        if t.group_id == "network" && t.granted {
            has_network = true;
        }
        if t.group_id == "devices" && t.granted {
            has_devices = true;
        }
        if t.group_id == "filesystem" && t.granted {
            has_host_or_home_fs = true;
        }
    }

    for (gid, title) in group_order {
        if let Some(list) = grouped.remove(gid) {
            let max_risk = list
                .iter()
                .map(|t| t.risk)
                .max_by_key(|r| risk_rank(*r))
                .unwrap_or(SecondPermissionRisk::Low);
            let granted_count = list.iter().filter(|t| t.granted).count();
            let summary = if granted_count == 0 {
                "Explicitly denied or restricted".into()
            } else {
                list.iter()
                    .take(3)
                    .map(|t| t.explanation.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            let items = list
                .into_iter()
                .map(|t| SecondPermissionDetail {
                    raw_token: t.raw,
                    explanation: t.explanation,
                    risk: t.risk,
                    state: if t.granted {
                        SecondPermissionState::Granted
                    } else {
                        SecondPermissionState::Absent
                    },
                })
                .collect();
            rows.push(SecondPermissionRow {
                group_id: gid.into(),
                title: title.into(),
                summary,
                risk: max_risk,
                state: if granted_count > 0 {
                    SecondPermissionState::Granted
                } else {
                    SecondPermissionState::Absent
                },
                items,
                malformed: 0,
            });
        }
    }

    // Absence rows when metadata does not request network, devices, or host/home files
    if !has_network {
        rows.push(SecondPermissionRow {
            group_id: "network".into(),
            title: "Network access".into(),
            summary: "No network access requested".into(),
            risk: SecondPermissionRisk::Low,
            state: SecondPermissionState::Absent,
            items: Vec::new(),
            malformed: 0,
        });
    }
    if !has_devices {
        rows.push(SecondPermissionRow {
            group_id: "devices".into(),
            title: "Device access".into(),
            summary: "No device access requested".into(),
            risk: SecondPermissionRisk::Low,
            state: SecondPermissionState::Absent,
            items: Vec::new(),
            malformed: 0,
        });
    }
    if !has_host_or_home_fs {
        rows.push(SecondPermissionRow {
            group_id: "filesystem".into(),
            title: "Filesystem access".into(),
            summary: "No access to home or host files requested".into(),
            risk: SecondPermissionRisk::Low,
            state: SecondPermissionState::Absent,
            items: Vec::new(),
            malformed: 0,
        });
    }

    if meta.malformed > 0 {
        rows.push(SecondPermissionRow {
            group_id: "malformed".into(),
            title: "Unparsed metadata entries".into(),
            summary: format!(
                "{} malformed metadata line(s) could not be parsed; review raw metadata",
                meta.malformed
            ),
            risk: SecondPermissionRisk::Medium,
            state: SecondPermissionState::Granted,
            items: Vec::new(),
            malformed: meta.malformed,
        });
    }

    (rows, meta.malformed)
}

pub fn diff_permissions(old: &ParsedMetadata, new: &ParsedMetadata) -> Vec<SecondPermissionDiffItem> {
    let old_tokens: BTreeSet<Token> = extract_tokens(old).into_iter().collect();
    let new_tokens: BTreeSet<Token> = extract_tokens(new).into_iter().collect();

    let mut diff = Vec::new();
    for t in new_tokens.difference(&old_tokens) {
        diff.push(SecondPermissionDiffItem {
            kind: SecondPermissionDiffKind::Added,
            group_id: t.group_id.into(),
            raw_token: t.raw.clone(),
            explanation: t.explanation.clone(),
            risk: t.risk,
        });
    }
    for t in old_tokens.difference(&new_tokens) {
        diff.push(SecondPermissionDiffItem {
            kind: SecondPermissionDiffKind::Removed,
            group_id: t.group_id.into(),
            raw_token: t.raw.clone(),
            explanation: t.explanation.clone(),
            risk: t.risk,
        });
    }
    diff
}

fn risk_rank(r: SecondPermissionRisk) -> u8 {
    match r {
        SecondPermissionRisk::Low => 1,
        SecondPermissionRisk::Medium => 2,
        SecondPermissionRisk::High => 3,
    }
}

fn extract_tokens(meta: &ParsedMetadata) -> Vec<Token> {
    let mut out = Vec::new();
    for (section, entries) in &meta.sections {
        match section.as_str() {
            "Application" | "Runtime" | "Extra Data" => {
                // App/Runtime identification header, except unknown permission-like keys
                continue;
            }
            _ if section.starts_with("Extension ") => {
                continue;
            }
            "Context" => {
                for (key, val) in entries {
                    for item in val.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                        out.push(classify_context_token(key, item));
                    }
                }
            }
            "Session Bus Policy" => {
                for (bus_name, policy) in entries {
                    out.push(classify_bus_token("session_bus", "Session Bus Policy", bus_name, policy, false));
                }
            }
            "System Bus Policy" => {
                for (bus_name, policy) in entries {
                    out.push(classify_bus_token("system_bus", "System Bus Policy", bus_name, policy, true));
                }
            }
            "Environment" => {
                for (var, val) in entries {
                    let risk = if var == "LD_PRELOAD" || var == "LD_LIBRARY_PATH" {
                        SecondPermissionRisk::High
                    } else {
                        SecondPermissionRisk::Low
                    };
                    out.push(Token {
                        group_id: "environment",
                        raw: format!("Environment={var}:{val}"),
                        explanation: format!("Sets environment variable {var}={val}"),
                        risk,
                        granted: true,
                    });
                }
            }
            other_group => {
                for (key, val) in entries {
                    out.push(Token {
                        group_id: "other",
                        raw: format!("{other_group}={key}:{val}"),
                        explanation: format!("Custom metadata entry [{other_group}] {key}={val}"),
                        risk: SecondPermissionRisk::Medium,
                        granted: true,
                    });
                }
            }
        }
    }
    out
}

fn classify_context_token(key: &str, item: &str) -> Token {
    let raw = format!("Context={key}:{item}");
    let negated = item.starts_with('!');
    let clean = item.strip_prefix('!').unwrap_or(item);

    match key {
        "filesystems" => {
            let (path_part, mode) = split_fs_mode(clean);
            if negated {
                return Token {
                    group_id: "filesystem",
                    raw,
                    explanation: format!("Denies filesystem access to {path_part}"),
                    risk: SecondPermissionRisk::Low,
                    granted: false,
                };
            }
            let ro = mode == Some("ro");
            let mode_label = match mode {
                Some("ro") => "read-only",
                Some("rw") => "read/write",
                Some("create") => "read/write/create",
                Some(m) => m,
                None => "read/write",
            };
            let is_broad = matches!(
                path_part,
                "host" | "host-os" | "host-etc" | "home" | "~" | "/"
            );
            let risk = match (is_broad, ro) {
                (true, false) => SecondPermissionRisk::High,
                (true, true) => SecondPermissionRisk::Medium,
                (false, false) => SecondPermissionRisk::Medium,
                (false, true) => SecondPermissionRisk::Low,
            };
            let target_desc = match path_part {
                "host" => "all system files (host)".into(),
                "host-os" => "host operating system files".into(),
                "host-etc" => "host /etc configuration files".into(),
                "home" => "all personal files (home directory)".into(),
                p => format!("path {p}"),
            };
            Token {
                group_id: "filesystem",
                raw,
                explanation: format!("Filesystem access ({mode_label}) to {target_desc}"),
                risk,
                granted: true,
            }
        }
        "persistent" => Token {
            group_id: "filesystem",
            raw,
            explanation: format!("Persistent data path ~/{clean}"),
            risk: SecondPermissionRisk::Low,
            granted: !negated,
        },
        "devices" => {
            if negated {
                return Token {
                    group_id: "devices",
                    raw,
                    explanation: format!("Denies device access ({clean})"),
                    risk: SecondPermissionRisk::Low,
                    granted: false,
                };
            }
            let (risk, desc) = match clean {
                "all" => (SecondPermissionRisk::High, "Full access to all hardware devices"),
                "input" => (SecondPermissionRisk::Medium, "Access to input devices"),
                "kvm" => (SecondPermissionRisk::Medium, "Access to KVM virtualization"),
                "usb" => (SecondPermissionRisk::Medium, "Access to USB devices"),
                "dri" => (SecondPermissionRisk::Low, "GPU hardware acceleration (DRI)"),
                "shm" => (SecondPermissionRisk::Low, "Shared memory (/dev/shm)"),
                _ => (SecondPermissionRisk::Medium, "Access to device class"),
            };
            Token {
                group_id: "devices",
                raw,
                explanation: if matches!(clean, "all" | "input" | "kvm" | "usb" | "dri" | "shm") {
                    desc.into()
                } else {
                    format!("Device access: {clean}")
                },
                risk,
                granted: true,
            }
        }
        "shared" => {
            if clean == "network" {
                Token {
                    group_id: "network",
                    raw,
                    explanation: if negated {
                        "Network access disabled".into()
                    } else {
                        "Full network access".into()
                    },
                    risk: if negated {
                        SecondPermissionRisk::Low
                    } else {
                        SecondPermissionRisk::Medium
                    },
                    granted: !negated,
                }
            } else if clean == "ipc" {
                Token {
                    group_id: "display_audio",
                    raw,
                    explanation: if negated {
                        "Host IPC namespace disabled".into()
                    } else {
                        "Shared IPC namespace".into()
                    },
                    risk: if negated {
                        SecondPermissionRisk::Low
                    } else {
                        SecondPermissionRisk::Medium
                    },
                    granted: !negated,
                }
            } else {
                Token {
                    group_id: "other",
                    raw,
                    explanation: format!("Shared subsystem: {item}"),
                    risk: SecondPermissionRisk::Medium,
                    granted: !negated,
                }
            }
        }
        "sockets" => {
            if negated {
                return Token {
                    group_id: "display_audio",
                    raw,
                    explanation: format!("Denies socket {clean}"),
                    risk: SecondPermissionRisk::Low,
                    granted: false,
                };
            }
            let (risk, desc) = match clean {
                "x11" => (
                    SecondPermissionRisk::High,
                    "X11 display server (can observe input across windows)",
                ),
                "fallback-x11" => (
                    SecondPermissionRisk::High,
                    "Fallback X11 display server when Wayland is unavailable",
                ),
                "wayland" => (SecondPermissionRisk::Low, "Wayland display server"),
                "pulseaudio" => (SecondPermissionRisk::Low, "PulseAudio / PipeWire sound"),
                "cups" => (SecondPermissionRisk::Low, "Printing system (CUPS)"),
                "ssh-auth" => (SecondPermissionRisk::High, "SSH authentication agent"),
                "gpg-agent" => (SecondPermissionRisk::High, "GPG agent access"),
                "session-bus" => (SecondPermissionRisk::High, "Unrestricted D-Bus session bus"),
                "system-bus" => (SecondPermissionRisk::High, "Unrestricted D-Bus system bus"),
                "pcsc" => (SecondPermissionRisk::Medium, "Smart card daemon (PC/SC)"),
                _ => (SecondPermissionRisk::Medium, "Socket access"),
            };
            Token {
                group_id: "display_audio",
                raw,
                explanation: if matches!(
                    clean,
                    "x11"
                        | "fallback-x11"
                        | "wayland"
                        | "pulseaudio"
                        | "cups"
                        | "ssh-auth"
                        | "gpg-agent"
                        | "session-bus"
                        | "system-bus"
                        | "pcsc"
                ) {
                    desc.into()
                } else {
                    format!("Socket access: {clean}")
                },
                risk,
                granted: true,
            }
        }
        "features" => {
            let (risk, desc) = match clean {
                "devel" => (SecondPermissionRisk::High, "Development / ptrace debugging"),
                "bluetooth" => (SecondPermissionRisk::Medium, "Bluetooth networking"),
                "canbus" => (SecondPermissionRisk::Medium, "CAN bus access"),
                "multiarch" => (SecondPermissionRisk::Low, "32-bit / multi-architecture binaries"),
                "per-app-dev-shm" => (SecondPermissionRisk::Low, "Per-application /dev/shm"),
                _ => (SecondPermissionRisk::Medium, "Sandbox feature"),
            };
            Token {
                group_id: "sandbox_features",
                raw,
                explanation: if matches!(
                    clean,
                    "devel" | "bluetooth" | "canbus" | "multiarch" | "per-app-dev-shm"
                ) {
                    desc.into()
                } else {
                    format!("Sandbox feature: {item}")
                },
                risk,
                granted: !negated,
            }
        }
        "unset-environment" => Token {
            group_id: "environment",
            raw,
            explanation: format!("Clears environment variable {item}"),
            risk: SecondPermissionRisk::Low,
            granted: true,
        },
        _ => Token {
            group_id: "other",
            raw,
            explanation: format!("Context {key}: {item}"),
            risk: SecondPermissionRisk::Medium,
            granted: !negated,
        },
    }
}

fn classify_bus_token(
    group_id: &'static str,
    group_label: &str,
    bus_name: &str,
    policy: &str,
    is_system: bool,
) -> Token {
    let raw = format!("{group_label}={bus_name}:{policy}");
    let p_lower = policy.trim().to_ascii_lowercase();
    let granted = p_lower != "none";
    let risk = match (is_system, p_lower.as_str()) {
        (_, "none") => SecondPermissionRisk::Low,
        (true, "own" | "talk") => SecondPermissionRisk::High,
        (true, "see") => SecondPermissionRisk::Medium,
        (false, "own") => SecondPermissionRisk::High,
        (false, "talk") => SecondPermissionRisk::Medium,
        (false, "see") => SecondPermissionRisk::Low,
        (true, _) => SecondPermissionRisk::High,
        (false, _) => SecondPermissionRisk::Medium,
    };
    let scope = if is_system { "system" } else { "session" };
    let explanation = match p_lower.as_str() {
        "none" => format!("Denies {scope} bus access to {bus_name}"),
        "see" => format!("Can see {scope} bus service {bus_name}"),
        "talk" => format!("Can talk to {scope} bus service {bus_name}"),
        "own" => format!("Can own {scope} bus name {bus_name}"),
        other => format!("Bus policy ({other}) for {bus_name}"),
    };
    Token {
        group_id,
        raw,
        explanation,
        risk,
        granted,
    }
}

fn split_fs_mode(s: &str) -> (&str, Option<&str>) {
    if let Some((path, mode)) = s.rsplit_once(':') {
        if matches!(mode, "ro" | "rw" | "create") {
            return (path, Some(mode));
        }
    }
    (s, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flatpak::metadata::parse_ini;

    #[test]
    fn risk_tiers_and_absence_and_malformed_work() {
        let meta = parse_ini(
            "[Context]\n\
             filesystems=xdg-download:ro;home;\n\
             devices=dri;\n\
             sockets=wayland;x11;\n\
             [Session Bus Policy]\n\
             org.freedesktop.Notifications=talk\n\
             [System Bus Policy]\n\
             org.freedesktop.UPower=talk\n",
        );
        let (rows, malformed) = build_permissions(&meta);
        assert_eq!(malformed, 0);
        // Network is absent -> explicit absence row
        let net = rows.iter().find(|r| r.group_id == "network").unwrap();
        assert_eq!(net.state, SecondPermissionState::Absent);
        assert!(net.summary.contains("No network"));

        // System bus talk is High risk; session bus talk is Medium
        let sys = rows.iter().find(|r| r.group_id == "system_bus").unwrap();
        assert_eq!(sys.risk, SecondPermissionRisk::High);
        let sess = rows.iter().find(|r| r.group_id == "session_bus").unwrap();
        assert_eq!(sess.risk, SecondPermissionRisk::Medium);
    }

    #[test]
    fn empty_metadata_produces_absence_rows_and_malformed_warning() {
        let meta = parse_ini("bad line without section\n");
        let (rows, malformed) = build_permissions(&meta);
        assert_eq!(malformed, 1);
        assert!(rows.iter().any(|r| r.group_id == "network" && r.state == SecondPermissionState::Absent));
        assert!(rows.iter().any(|r| r.group_id == "devices" && r.state == SecondPermissionState::Absent));
        assert!(rows.iter().any(|r| r.group_id == "filesystem" && r.state == SecondPermissionState::Absent));
        assert!(rows.iter().any(|r| r.group_id == "malformed" && r.malformed == 1));
    }

    #[test]
    fn diffs_added_and_removed_permissions() {
        let old = parse_ini("[Context]\nshared=network;\nfilesystems=xdg-download:ro;\n");
        let new = parse_ini("[Context]\nshared=network;\nfilesystems=home;\n");
        let diff = diff_permissions(&old, &new);
        assert!(diff
            .iter()
            .any(|d| d.kind == SecondPermissionDiffKind::Added && d.raw_token == "Context=filesystems:home"));
        assert!(diff
            .iter()
            .any(|d| d.kind == SecondPermissionDiffKind::Removed && d.raw_token == "Context=filesystems:xdg-download:ro"));
    }
}
