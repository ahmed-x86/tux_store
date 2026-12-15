#!/bin/bash
STATE_FILE="/etc/tux-store-cloudflare-warp-gaming.state"
if [ -f "$STATE_FILE" ]; then
    # shellcheck disable=SC1090
    . "$STATE_FILE" || true
    if [ "${WARP_INSTALLED_BY_ADDON:-no}" = "yes" ] && [ -n "${WARP_PKG_NAME:-}" ]; then
        printf '%s\n' "$WARP_PKG_NAME"
    fi
fi
exit 0
