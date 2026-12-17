#!/bin/bash
# Reads back what the install/update did (APT).  Usage: inspect.sh <pkg|version|warp>
#   pkg     package name WARP was installed with by this add-on ("" if it was already there)
#   version installed version "<WARP package version>.<ADDON_REV>" (fails if something selected is missing)
#   warp    connected | disconnected | skipped
export LC_ALL=C
STATE_FILE="/etc/tux-store-cloudflare-warp-gaming.state"
COMPS=" ${TUX_VAR_COMPONENTS:-} "
has_comp() { case "$COMPS" in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
state_get() { [ -r "$STATE_FILE" ] || return 0; sed -n "s/^$1=\"\\(.*\\)\"\$/\\1/p" "$STATE_FILE" | tail -n1; }
connected() { warp-cli --accept-tos status 2>/dev/null | grep -iE '(^|[[:space:]:])connected([[:space:].]|$)' >/dev/null; }
warp_owner() {
    command -v warp-cli >/dev/null 2>&1 || return 0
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

case "${1:-}" in
pkg)
    if [ "$(state_get WARP_INSTALLED_BY_ADDON)" = "yes" ]; then state_get WARP_PKG_NAME; fi
    ;;
warp)
    if ! has_comp warp; then echo skipped
    elif connected; then echo connected
    else echo disconnected; fi
    ;;
version)
    if has_comp warp && ! command -v warp-cli >/dev/null 2>&1; then
        echo "Cloudflare WARP (warp-cli) is not installed." >&2; exit 1
    fi
    if has_comp net_tuning && [ ! -e /etc/sysctl.d/99-tux-gaming-net.conf ]; then
        echo "The kernel tuning file was not written." >&2; exit 1
    fi
    if has_comp wifi_tuning && [ ! -e /etc/NetworkManager/conf.d/99-tux-gaming-wifi-powersave.conf ]; then
        echo "The Wi-Fi tuning file was not written." >&2; exit 1
    fi
    latest="${TUX_VAR_LATEST_VERSION:-0.1}"      # "<W>.<REV>"
    rev="${latest##*.}"; w="${latest%.*}"
    # When we manage the package, report what is really installed; otherwise treat WARP as up to date.
    if has_comp warp && [ "$(warp_owner)" = "cloudflare-warp" ]; then
        w="$(dpkg-query -W -f='${Status}\t${Version}\n' cloudflare-warp 2>/dev/null | awk -F'\t' '$1=="install ok installed" {print $2; exit}')"
    fi
    printf '%s.%s\n' "${w:-0}" "${rev:-0}"
    ;;
*) echo "usage: inspect.sh pkg|version|warp" >&2; exit 2 ;;
esac
