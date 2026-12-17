#!/bin/bash
# User-level part of uninstall: disconnect WARP and stop the tray, only if this add-on installed WARP.
STATE_FILE="/etc/tux-store-cloudflare-warp-gaming.state"
by_addon=""
[ -r "$STATE_FILE" ] && by_addon="$(sed -n 's/^WARP_INSTALLED_BY_ADDON="\(.*\)"$/\1/p' "$STATE_FILE" | tail -n1)"
if [ "$by_addon" = "yes" ]; then
    command -v warp-cli >/dev/null 2>&1 && { warp-cli --accept-tos disconnect >/dev/null 2>&1 || true; }
    systemctl --user disable --now warp-taskbar.service >/dev/null 2>&1 || true
fi
exit 0
