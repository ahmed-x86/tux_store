#!/bin/bash
# Pre-flight checks (APT).  Usage: check-requirements.sh <install|update|remove>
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
    pkg="$(dpkg-query -S "$bin" 2>/dev/null | head -n1 | cut -d: -f1 || true)"
    [ -n "$pkg" ] || pkg="$(dpkg-query -S "$real" 2>/dev/null | head -n1 | cut -d: -f1 || true)"
    if [ -z "$pkg" ] && dpkg-query -L cloudflare-warp 2>/dev/null | grep -qxE "(/usr)?/bin/warp-cli"; then
        pkg="cloudflare-warp"
    fi
    printf '%s' "$pkg"
}

problems=""
add() { problems="${problems:+$problems$'\n'}$1"; }

for t in pkexec systemctl apt-get dpkg-query dpkg; do
    have "$t" || add "The required tool '$t' is missing."
done
[ ! -e /var/lib/dpkg/lock-frontend ] || add "apt is locked (/var/lib/dpkg/lock-frontend exists). Wait for any other package manager to finish, then try again."

if [ "$MODE" != "remove" ]; then
    have curl || add "The required tool 'curl' is missing (sudo apt-get install curl)."

    if has_comp warp && have apt-get; then
        owner="$(warp_owner)"
        # WARP is managed by us when absent or owned by cloudflare-warp.
        if { ! have warp-cli || [ "$owner" = "cloudflare-warp" ]; }; then
            if ! grep -rq "pkg\.cloudflareclient\.com" /etc/apt/sources.list /etc/apt/sources.list.d/ 2>/dev/null; then
                have gpg || add "The required tool 'gpg' is missing (sudo apt-get install gpg)."
                if have curl; then
                    code="$(curl -sS -o /dev/null -I --max-time 8 -w '%{http_code}' https://pkg.cloudflareclient.com/pubkey.gpg 2>/dev/null || true)"
                    case "$code" in ""|000) add "Cannot reach pkg.cloudflareclient.com. Check your internet connection and try again." ;; esac
                fi
            fi
        fi
    fi
fi

[ -z "$problems" ] || printf '%s\n' "$problems"
exit 0
