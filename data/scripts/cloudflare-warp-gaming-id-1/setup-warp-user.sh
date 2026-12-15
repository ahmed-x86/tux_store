#!/bin/bash
# Registers and connects Cloudflare WARP.  Usage: setup-warp-user.sh <install|update>   (normal user)
#  install: register, mode "warp", tray icon, connect.
#  update : only registers if needed and reconnects if WARP was connected before the update.
# The current WARP client uses MASQUE by default; if it cannot connect, WireGuard is tried
# (and the other way round), and the first protocol that really carries traffic is kept.
set -Eeuo pipefail
export LC_ALL=C
MODE="${1:-install}"
STATE_FILE="/etc/tux-store-cloudflare-warp-gaming.state"
COMPS=" ${TUX_VAR_COMPONENTS:-} "
case "$COMPS" in *" warp "*) ;; *) exit 0 ;; esac

command -v warp-cli >/dev/null 2>&1 || { echo "warp-cli not found after installation." >&2; exit 1; }
wcli() { warp-cli --accept-tos "$@"; }
connected() { wcli status 2>/dev/null | grep -iE '(^|[[:space:]:])connected([[:space:].]|$)' >/dev/null; }
state_get() { [ -r "$STATE_FILE" ] || return 0; sed -n "s/^$1=\"\\(.*\\)\"\$/\\1/p" "$STATE_FILE" | tail -n1; }

wait_connected() {   # <seconds>
    
    for _ in $(seq 1 "$1"); do connected && return 0; sleep 1; done
    return 1
}
traffic_through_warp() {   # <tries>: Cloudflare's own trace page reports warp=on|plus
    local t
    for _ in $(seq 1 "$1"); do
        t="$(curl -fsS --max-time 8 https://www.cloudflare.com/cdn-cgi/trace 2>/dev/null || true)"
        if printf '%s\n' "$t" | grep -E '^warp=(on|plus)$' >/dev/null; then
            printf '%s\n' "$t" | grep -E '^(colo|loc)=' || true
            return 0
        fi
        sleep 2
    done
    return 1
}
try_protocol() {
    echo "Trying WARP tunnel protocol: $1"
    wcli tunnel protocol set "$1" >/dev/null 2>&1 || echo "  (this warp-cli cannot select the protocol)"
    wcli connect >/dev/null 2>&1 || true
    if wait_connected 20 && traffic_through_warp 4; then return 0; fi
    wcli disconnect >/dev/null 2>&1 || true
    return 1
}

# warp-svc needs a moment after (re)start
for _ in $(seq 1 20); do wcli status >/dev/null 2>&1 && break; sleep 1; done

wcli registration show >/dev/null 2>&1 || wcli registration new
if [ "$MODE" = "install" ]; then
    wcli mode warp
    if systemctl --user list-unit-files warp-taskbar.service >/dev/null 2>&1; then
        systemctl --user enable --now warp-taskbar.service >/dev/null 2>&1 || true
    fi
elif [ "$(state_get WARP_WAS_CONNECTED)" != "yes" ]; then
    echo "WARP was disconnected before the update. Leaving it disconnected."
    exit 0
fi

if [ "$MODE" = "update" ]; then
    wcli connect >/dev/null 2>&1 || true
    if wait_connected 20 && traffic_through_warp 4; then echo "WARP reconnected."; exit 0; fi
    wcli disconnect >/dev/null 2>&1 || true
fi
for p in MASQUE WireGuard; do
    if try_protocol "$p"; then echo "WARP is connected using $p."; exit 0; fi
done
echo "WARP is installed but could not connect (tried MASQUE and WireGuard)."
wcli status || true
exit 0
