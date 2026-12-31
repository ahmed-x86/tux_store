//! Stable error classification and plain-language user messages for Flatpak.

use tux_abi::second_package_manager::SecondManagerError;

/// Truncate stderr safely for error details without leaking large dumps.
pub(crate) fn concise_detail(stderr: &str, exit_code: Option<i32>) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let tail = if lines.len() > 4 {
        lines[lines.len() - 4..].join(" | ")
    } else {
        lines.join(" | ")
    };
    let mut out = if tail.is_empty() {
        match exit_code {
            Some(c) => format!("exit code {c}"),
            None => "process terminated unexpectedly".into(),
        }
    } else {
        tail
    };
    if out.len() > 280 {
        out.truncate(277);
        while !out.is_char_boundary(out.len()) {
            out.pop();
        }
        out.push_str("...");
    }
    out
}

/// Map a failed `flatpak` or `pkexec` invocation to a stable [`SecondManagerError`].
pub(crate) fn classify_cli_failure(
    stderr: &str,
    exit_code: Option<i32>,
    timed_out: bool,
    cancelled: bool,
) -> SecondManagerError {
    if cancelled {
        return SecondManagerError::Cancelled;
    }
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("not authorized")
        || lower.contains("authentication")
        || lower.contains("polkit")
        || lower.contains("dismissed")
        || lower.contains("request dismissed")
        || exit_code == Some(126)
        || exit_code == Some(127) && lower.contains("pkexec")
    {
        return SecondManagerError::PermissionDenied {
            detail: concise_detail(stderr, exit_code),
        };
    }
    if lower.contains("no remote refs found")
        || lower.contains("no such remote")
        || (lower.contains("remote") && lower.contains("not found"))
        || lower.contains("no remotes configured")
    {
        let remote = extract_remote_name(stderr).unwrap_or_default();
        return SecondManagerError::RemoteNotFound { remote };
    }
    if lower.contains("nothing matches")
        || lower.contains("no such ref")
        || lower.contains("is not installed")
        || lower.contains("no installed refs")
    {
        return SecondManagerError::NotFound {
            detail: concise_detail(stderr, exit_code),
        };
    }
    if timed_out {
        return SecondManagerError::CommandFailed {
            detail: "Flatpak command timed out.".into(),
        };
    }
    SecondManagerError::CommandFailed {
        detail: concise_detail(stderr, exit_code),
    }
}

fn extract_remote_name(stderr: &str) -> Option<String> {
    for marker in ["Remote \"", "remote \"", "Remote '", "remote '"] {
        if let Some((_, rest)) = stderr.split_once(marker) {
            let quote = marker.chars().last()?;
            if let Some((name, _)) = rest.split_once(quote) {
                if !name.is_empty() && name.len() <= 128 {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_polkit_and_remote_and_not_found_and_cancel() {
        assert_eq!(
            classify_cli_failure("anything", Some(130), false, true),
            SecondManagerError::Cancelled
        );
        assert!(matches!(
            classify_cli_failure("Error executing command as another user: Request dismissed", Some(126), false, false),
            SecondManagerError::PermissionDenied { .. }
        ));
        assert_eq!(
            classify_cli_failure("error: Remote \"flathub\" not found", Some(1), false, false),
            SecondManagerError::RemoteNotFound {
                remote: "flathub".into()
            }
        );
        assert!(matches!(
            classify_cli_failure("error: Nothing matches org.example.Missing", Some(1), false, false),
            SecondManagerError::NotFound { .. }
        ));
    }
}
