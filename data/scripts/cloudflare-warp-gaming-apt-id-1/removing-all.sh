#!/bin/bash
# Root part of uninstall (APT, through pkexec): restores YOUR previous settings and removes what we added.
set -Eeuo pipefail
export LC_ALL=C
export DEBIAN_FRONTEND=noninteractive
trap 'echo "removing-all.sh: failed at line $LINENO: $BASH_COMMAND" >&2' ERR

STATE_FILE="/etc/tux-store-cloudflare-warp-gaming.state"
STATE_DIR="/var/lib/tux-store-cloudflare-warp-gaming"
NM_BK="$STATE_DIR/nm"
have() { command -v "$1" >/dev/null 2>&1; }
state_get() { [ -r "$STATE_FILE" ] || return 0; sed -n "s/^$1=\"\\(.*\\)\"\$/\\1/p" "$STATE_FILE" | tail -n1; }
bk_get() { awk -F= -v k="$2" '$1==k {sub(/^[^=]*=/,""); print; exit}' "$NM_BK/$1.orig" 2>/dev/null || true; }

WARP_BY_ADDON="$(state_get WARP_INSTALLED_BY_ADDON)"
WARP_REPO_BY_ADDON="$(state_get WARP_REPO_ADDED_BY_ADDON)"
WARP_PKG_NAME="$(state_get WARP_PKG_NAME)"
UUIDS="$(state_get MODIFIED_NM_UUIDS)"
ORIG_TCP_CC="$(state_get ORIG_TCP_CC)"
ORIG_QDISC="$(state_get ORIG_QDISC)"
ORIG_MTU_PROBING="$(state_get ORIG_MTU_PROBING)"

# 1. Drop-in files created by this add-on
if [ -e /etc/sysctl.d/99-tux-gaming-net.conf ]; then
    rm -f /etc/sysctl.d/99-tux-gaming-net.conf
    sysctl -w "net.ipv4.tcp_congestion_control=${ORIG_TCP_CC:-cubic}" >/dev/null 2>&1 || true
    [ -z "$ORIG_QDISC" ] || sysctl -w "net.core.default_qdisc=$ORIG_QDISC" >/dev/null 2>&1 || true
    [ -z "$ORIG_MTU_PROBING" ] || sysctl -w "net.ipv4.tcp_mtu_probing=$ORIG_MTU_PROBING" >/dev/null 2>&1 || true
    sysctl -w net.ipv6.conf.all.disable_ipv6=0 net.ipv6.conf.default.disable_ipv6=0 >/dev/null 2>&1 || true
fi
rm -f /etc/modprobe.d/99-tux-gaming-iwlwifi.conf \
      /etc/NetworkManager/conf.d/99-tux-gaming-wifi-powersave.conf
if [ -e /etc/systemd/resolved.conf.d/99-tux-gaming-dns.conf ]; then
    rm -f /etc/systemd/resolved.conf.d/99-tux-gaming-dns.conf
    if systemctl is-active --quiet systemd-resolved 2>/dev/null; then systemctl restart systemd-resolved || true; fi
fi

# 2. NetworkManager profiles: restore the saved originals
if have nmcli && systemctl is-active --quiet NetworkManager 2>/dev/null; then
    for uuid in $UUIDS; do
        dns="$(bk_get "$uuid" ipv4.dns)"; ign="$(bk_get "$uuid" ipv4.ignore-auto-dns)"
        v6="$(bk_get "$uuid" ipv6.method)"; ps="$(bk_get "$uuid" 802-11-wireless.powersave)"
        nmcli connection modify uuid "$uuid" ipv4.dns "$dns" ipv4.ignore-auto-dns "${ign:-no}" ipv6.method "${v6:-auto}" >/dev/null 2>&1 || continue
        nmcli connection modify uuid "$uuid" 802-11-wireless.powersave "${ps:-0}" >/dev/null 2>&1 || true
        dev="$(nmcli -t -f UUID,DEVICE connection show --active 2>/dev/null | awk -F: -v u="$uuid" '$1==u {print $2; exit}')"
        if [ -n "$dev" ]; then
            nmcli device reapply "$dev" >/dev/null 2>&1 || nmcli connection up uuid "$uuid" >/dev/null 2>&1 || true
        fi
    done
fi

# 3. WARP package & repo: only if this add-on installed/added them
pkgs=""
if [ "$WARP_BY_ADDON" = "yes" ] && [ -n "$WARP_PKG_NAME" ]; then
    pkgs="$WARP_PKG_NAME"
elif [ -n "${TUX_VAR_RECORDED_PACKAGES:-}" ]; then
    pkgs="$TUX_VAR_RECORDED_PACKAGES"
fi
if [ -n "$pkgs" ]; then
    systemctl disable --now warp-svc.service >/dev/null 2>&1 || true
    for p in $pkgs; do
        printf '%s' "$p" | grep -E '^[A-Za-z0-9@._+-]+$' >/dev/null || { echo "Refusing odd package name: $p" >&2; continue; }
        if dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed"; then
            apt-get remove -y "$p"
        fi
    done
    rm -rf /var/lib/cloudflare-warp
fi

if [ "$WARP_REPO_BY_ADDON" = "yes" ]; then
    rm -f /etc/apt/sources.list.d/cloudflare-client.list \
          /usr/share/keyrings/cloudflare-warp-archive-keyring.gpg
    apt-get update -qq >/dev/null 2>&1 || true
fi

rm -rf "$STATE_DIR" "$STATE_FILE"
exit 0
