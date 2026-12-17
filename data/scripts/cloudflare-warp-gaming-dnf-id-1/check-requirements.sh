#!/bin/bash
# Pre-flight checks (DNF).  Usage: check-requirements.sh <install|update|remove>
# Prints the problem(s) and exits 0; prints nothing when everything is fine.
export LC_ALL=C
MODE="${1:-install}"
COMPS=" ${TUX_VAR_COMPONENTS:-} "
has_comp() { case "$COMPS" in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
have() { command -v "$1" >/dev/null 2>&1; }

warp_owner() {
    have warp-cli || return 0
    local bin real pkg
    bin="$(command -v warp-cli)"
    real="$(readlink -f "$bin" 2>/dev/null || printf '%s' "$bin")"
    pkg="$(rpm -qf --qf '%{NAME}\n' "$bin" 2>/dev/null | head -n1 || true)"
    [ -n "$pkg" ] || pkg="$(rpm -qf --qf '%{NAME}\n' "$real" 2>/dev/null | head -n1 || true)"
    printf '%s' "$pkg"
}

problems=""
add() { problems="${problems:+$problems$'\n'}$1"; }

for t in pkexec systemctl dnf rpm; do
    have "$t" || add "The required tool '$t' is missing."
done
if have pgrep && { pgrep -x dnf >/dev/null 2>&1 || pgrep -x dnf5 >/dev/null 2>&1; }; then
    add "dnf is already running. Wait for any other package manager to finish, then try again."
fi

if [ "$MODE" != "remove" ]; then
    have curl || add "The required tool 'curl' is missing (sudo dnf install curl)."

    if has_comp warp && have dnf; then
        owner="$(warp_owner)"
        # WARP is managed by us when absent or owned by cloudflare-warp.
        if { ! have warp-cli || [ "$owner" = "cloudflare-warp" ]; }; then
            if ! grep -rq "pkg\.cloudflareclient\.com" /etc/yum.repos.d/ 2>/dev/null; then
                if have curl; then
                    code="$(curl -sS -o /dev/null -I --max-time 8 -w '%{http_code}' https://pkg.cloudflareclient.com/cloudflare-warp-ascii.repo 2>/dev/null || true)"
                    case "$code" in ""|000) add "Cannot reach pkg.cloudflareclient.com. Check your internet connection and try again." ;; esac
                fi
            fi
        fi
    fi
fi

[ -z "$problems" ] || printf '%s\n' "$problems"
exit 0
