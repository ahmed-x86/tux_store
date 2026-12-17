#!/bin/bash
# Root part of install / update (APT).  Usage: install-system.sh <install|update>   (runs through pkexec)
#
#  1. Cloudflare WARP  - adds pkg.cloudflareclient.com APT repo if needed and installs/upgrades cloudflare-warp;
#                        a WARP that came from somewhere else is never touched.
#  2. TCP tuning       - BBR + fq + MTU probing; the previous runtime values are saved.
#  3. Wi-Fi tuning     - power saving off (NetworkManager, iw, Intel driver options after reboot).
#  4. DNS / IPv6       - fast DNS; IPv6 is disabled ONLY on connections where it is really broken.
#  Every NetworkManager profile we touch is backed up first, so Uninstall restores YOUR settings.
set -Eeuo pipefail
export LC_ALL=C
export DEBIAN_FRONTEND=noninteractive
trap 'echo "install-system.sh: failed at line $LINENO: $BASH_COMMAND" >&2' ERR

# $1 = install | update (both run the same idempotent logic)
WARP_PKG="cloudflare-warp"
REPO_LIST="/etc/apt/sources.list.d/cloudflare-client.list"
KEYRING="/usr/share/keyrings/cloudflare-warp-archive-keyring.gpg"
STATE_FILE="/etc/tux-store-cloudflare-warp-gaming.state"
STATE_DIR="/var/lib/tux-store-cloudflare-warp-gaming"
NM_BK="$STATE_DIR/nm"
SYSCTL_FILE="/etc/sysctl.d/99-tux-gaming-net.conf"
NM_CONF="/etc/NetworkManager/conf.d/99-tux-gaming-wifi-powersave.conf"
MODPROBE_FILE="/etc/modprobe.d/99-tux-gaming-iwlwifi.conf"
RESOLVED_FILE="/etc/systemd/resolved.conf.d/99-tux-gaming-dns.conf"
DNS_SERVERS="1.1.1.1 1.0.0.1 8.8.8.8"

COMPS=" ${TUX_VAR_COMPONENTS:-} "
has_comp() { case "$COMPS" in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
have() { command -v "$1" >/dev/null 2>&1; }
log() { printf '%s\n' "$*"; }

# ---- state ------------------------------------------------------------------
state_get() { [ -r "$STATE_FILE" ] || return 0; sed -n "s/^$1=\"\\(.*\\)\"\$/\\1/p" "$STATE_FILE" | tail -n1; }
kv() { printf '%s="%s"\n' "$1" "$(printf '%s' "$2" | tr -d '"\\$`\n')"; }
WARP_BY_ADDON="$(state_get WARP_INSTALLED_BY_ADDON)"; WARP_BY_ADDON="${WARP_BY_ADDON:-no}"
WARP_REPO_BY_ADDON="$(state_get WARP_REPO_ADDED_BY_ADDON)"; WARP_REPO_BY_ADDON="${WARP_REPO_BY_ADDON:-no}"
WARP_PKG_NAME="$(state_get WARP_PKG_NAME)"
MODIFIED_NM_UUIDS="$(state_get MODIFIED_NM_UUIDS)"
ORIG_TCP_CC="$(state_get ORIG_TCP_CC)"
ORIG_QDISC="$(state_get ORIG_QDISC)"
ORIG_MTU_PROBING="$(state_get ORIG_MTU_PROBING)"
WARP_WAS_CONNECTED="no"

state_save() {
    local tmp="$STATE_FILE.tmp.$$"
    {
        echo "# Managed by Tux Store (cloudflare-warp-gaming-apt-id-1). Do not edit."
        kv WARP_INSTALLED_BY_ADDON "$WARP_BY_ADDON"
        kv WARP_REPO_ADDED_BY_ADDON "$WARP_REPO_BY_ADDON"
        kv WARP_PKG_NAME "$WARP_PKG_NAME"
        kv WARP_WAS_CONNECTED "$WARP_WAS_CONNECTED"
        kv MODIFIED_NM_UUIDS "$MODIFIED_NM_UUIDS"
        kv ORIG_TCP_CC "$ORIG_TCP_CC"
        kv ORIG_QDISC "$ORIG_QDISC"
        kv ORIG_MTU_PROBING "$ORIG_MTU_PROBING"
    } > "$tmp"
    chmod 644 "$tmp"; mv -f "$tmp" "$STATE_FILE"
}

# ---- NetworkManager helpers --------------------------------------------------
nm_active() { have nmcli && systemctl is-active --quiet NetworkManager 2>/dev/null; }
nm_profiles() {   # prints "uuid device kind" for active Wi-Fi / Ethernet profiles
    local uuid type dev kind
    nmcli -t -f UUID,TYPE,DEVICE connection show --active 2>/dev/null | while IFS=: read -r uuid type dev; do
        case "$type" in 802-11-wireless|wifi) kind=wifi ;; 802-3-ethernet|ethernet) kind=ethernet ;; *) continue ;; esac
        [ -n "$uuid" ] && printf '%s %s %s\n' "$uuid" "$dev" "$kind"
    done
    return 0
}
nm_get() { nmcli -g "$2" connection show uuid "$1" 2>/dev/null | head -n1 || true; }
nm_backup() {     # save the original values once (never overwritten by a re-run / update)
    local f="$NM_BK/$1.orig"
    [ -e "$f" ] && return 0
    mkdir -p "$NM_BK"
    {
        printf 'ipv4.dns=%s\n' "$(nm_get "$1" ipv4.dns)"
        printf 'ipv4.ignore-auto-dns=%s\n' "$(nm_get "$1" ipv4.ignore-auto-dns)"
        printf 'ipv6.method=%s\n' "$(nm_get "$1" ipv6.method)"
        printf '802-11-wireless.powersave=%s\n' "$(nm_get "$1" 802-11-wireless.powersave | awk '{print $1}')"
    } > "$f"
}
nm_touch() {      # remember the profile + apply the change without a full reconnect when possible
    case " $MODIFIED_NM_UUIDS " in *" $1 "*) ;; *) MODIFIED_NM_UUIDS="${MODIFIED_NM_UUIDS:+$MODIFIED_NM_UUIDS }$1" ;; esac
    if [ -n "$2" ] && nmcli device reapply "$2" >/dev/null 2>&1; then return 0; fi
    nmcli connection up uuid "$1" >/dev/null 2>&1 || true
}
warp_connected() { have warp-cli && warp-cli --accept-tos status 2>/dev/null | grep -iE '(^|[[:space:]:])connected([[:space:].]|$)' >/dev/null; }
warp_owner() {
    have warp-cli || return 0
    local bin real pkg
    bin="$(command -v warp-cli)"
    real="$(readlink -f "$bin" 2>/dev/null || printf '%s' "$bin")"
    pkg="$(dpkg-query -S "$bin" 2>/dev/null | head -n1 | cut -d: -f1 || true)"
    [ -n "$pkg" ] || pkg="$(dpkg-query -S "$real" 2>/dev/null | head -n1 | cut -d: -f1 || true)"
    if [ -z "$pkg" ] && dpkg-query -L "$WARP_PKG" 2>/dev/null | grep -qxE "(/usr)?/bin/warp-cli"; then
        pkg="$WARP_PKG"
    fi
    printf '%s' "$pkg"
}

# ---- 1. Cloudflare WARP ------------------------------------------------------
detect_codename() {
    local c candidates="" id="" like=""
    if [ -r /etc/os-release ]; then
        # shellcheck disable=SC1091
        . /etc/os-release
        id="${ID:-}"; like="${ID_LIKE:-}"
        for c in "${UBUNTU_CODENAME:-}" "${DEBIAN_CODENAME:-}" "${VERSION_CODENAME:-}"; do
            [ -n "$c" ] && candidates="$candidates $c"
        done
    fi
    if have lsb_release; then
        c="$(lsb_release -cs 2>/dev/null || true)"
        [ -n "$c" ] && candidates="$candidates $c"
    fi
    case " $id $like " in
        *" debian "*) candidates="$candidates trixie bookworm bullseye" ;;
        *)            candidates="$candidates noble jammy focal bookworm" ;;
    esac
    for c in $candidates; do
        if curl -fsIL --max-time 8 "https://pkg.cloudflareclient.com/dists/$c/Release" >/dev/null 2>&1; then
            printf '%s' "$c"
            return 0
        fi
    done
    return 1
}

ensure_cloudflare_apt_repo() {
    if grep -rq "pkg\.cloudflareclient\.com" /etc/apt/sources.list /etc/apt/sources.list.d/ 2>/dev/null; then
        return 0
    fi
    local codename tmp_key
    codename="$(detect_codename)" || { echo "Could not find a supported Cloudflare WARP APT repository for this distribution." >&2; return 1; }
    log "WARP: adding Cloudflare official APT repository ($codename)..."
    mkdir -p /usr/share/keyrings /etc/apt/sources.list.d
    tmp_key="$(mktemp /tmp/tux-warp-key.XXXXXX)"
    if ! curl -fsSL --max-time 20 https://pkg.cloudflareclient.com/pubkey.gpg | gpg --yes --dearmor --output "$tmp_key"; then
        rm -f "$tmp_key"
        return 1
    fi
    chmod 644 "$tmp_key"
    mv -f "$tmp_key" "$KEYRING"
    printf 'deb [signed-by=%s] https://pkg.cloudflareclient.com/ %s main\n' "$KEYRING" "$codename" > "$REPO_LIST"
    chmod 644 "$REPO_LIST"
    WARP_REPO_BY_ADDON="yes"
}

apt_candidate_version() {
    local cand
    cand="$(apt-cache policy "$WARP_PKG" 2>/dev/null | awk '/Candidate:/ {print $2; exit}' || true)"
    [ "$cand" = "(none)" ] && cand=""
    printf '%s' "$cand"
}

apply_warp() {
    local owner before target
    owner="$(warp_owner)"
    if warp_connected; then WARP_WAS_CONNECTED="yes"; fi   # lets the update restore the connection
    if have warp-cli && [ "$owner" != "$WARP_PKG" ]; then
        log "WARP: provided by '${owner:-a non-apt install}'. The package is left untouched."
    else
        before="$(dpkg-query -W -f='${Status}\t${Version}\n' "$WARP_PKG" 2>/dev/null | awk -F'\t' '$1=="install ok installed" {print $2; exit}' || true)"
        ensure_cloudflare_apt_repo
        apt-get update
        target="$(apt_candidate_version)"
        if [ -n "$before" ] && { [ -z "$target" ] || dpkg --compare-versions "$before" ge "$target"; }; then
            log "WARP: $WARP_PKG $before is up to date."
        else
            if [ -n "$before" ]; then log "WARP: upgrading $before to ${target:-latest}"; else log "WARP: installing $WARP_PKG ${target:-latest}"; fi
            apt-get install -y "$WARP_PKG"
            if [ -z "$before" ]; then WARP_BY_ADDON="yes"; WARP_PKG_NAME="$WARP_PKG"; fi
            [ -z "$before" ] || systemctl restart warp-svc.service 2>/dev/null || true
        fi
    fi
    systemctl enable --now warp-svc.service
}

# ---- 2. TCP tuning -----------------------------------------------------------
apply_net_tuning() {
    if [ ! -e "$SYSCTL_FILE" ] && [ -z "$ORIG_TCP_CC" ]; then
        ORIG_TCP_CC="$(sysctl -n net.ipv4.tcp_congestion_control 2>/dev/null || true)"
        ORIG_QDISC="$(sysctl -n net.core.default_qdisc 2>/dev/null || true)"
        ORIG_MTU_PROBING="$(sysctl -n net.ipv4.tcp_mtu_probing 2>/dev/null || true)"
    fi
    modprobe sch_fq 2>/dev/null || true
    modprobe tcp_bbr 2>/dev/null || true
    mkdir -p /etc/sysctl.d
    {
        echo "# Managed by Tux Store (cloudflare-warp-gaming-apt-id-1). Removed on uninstall."
        if modinfo sch_fq >/dev/null 2>&1 || grep -w sch_fq /proc/modules >/dev/null 2>&1; then
            echo "net.core.default_qdisc = fq"
        fi
        if grep -w bbr /proc/sys/net/ipv4/tcp_available_congestion_control >/dev/null 2>&1; then
            echo "net.ipv4.tcp_congestion_control = bbr"
        fi
        echo "net.ipv4.tcp_mtu_probing = 1"
    } > "$SYSCTL_FILE"
    sysctl -w net.ipv6.conf.all.disable_ipv6=0 net.ipv6.conf.default.disable_ipv6=0 >/dev/null 2>&1 || true
    sysctl -p "$SYSCTL_FILE" >/dev/null 2>&1 || true
    log "TCP: BBR/fq/MTU probing applied."
}

# ---- 3. Wi-Fi tuning ---------------------------------------------------------
apply_wifi_tuning() {
    local uuid dev kind wdir iface
    mkdir -p /etc/NetworkManager/conf.d
    printf '# Managed by Tux Store (cloudflare-warp-gaming-apt-id-1)\n[connection]\nwifi.powersave = 2\n' > "$NM_CONF"
    if nm_active; then
        while read -r uuid dev kind; do
            [ "$kind" = "wifi" ] || continue
            nm_backup "$uuid"
            if nmcli connection modify uuid "$uuid" 802-11-wireless.powersave 2 >/dev/null 2>&1; then
                nm_touch "$uuid" "$dev"; log "Wi-Fi: power saving disabled on profile $uuid"
            fi
        done < <(nm_profiles)
    fi
    if have iw; then
        for wdir in /sys/class/net/*/wireless; do
            [ -d "$wdir" ] || continue
            iface="$(basename "$(dirname "$wdir")")"
            iw dev "$iface" set power_save off 2>/dev/null || true
        done
    fi
    if lsmod 2>/dev/null | grep '^iwlwifi ' >/dev/null; then
        mkdir -p /etc/modprobe.d
        printf '# Managed by Tux Store (cloudflare-warp-gaming-apt-id-1)\noptions iwlwifi power_save=0 uapsd_disable=1\noptions iwlmvm power_scheme=1\n' > "$MODPROBE_FILE"
        log "Wi-Fi: Intel driver options written (reboot to apply)."
    fi
}

# ---- 4. DNS + IPv6 -----------------------------------------------------------
ipv6_works() { curl -6 -fsS --max-time 6 -o /dev/null https://www.cloudflare.com/cdn-cgi/trace 2>/dev/null; }

apply_dns_ipv6() {
    local uuid dev kind method probed="" broken=""
    if nm_active; then
        while read -r uuid dev kind; do
            nm_backup "$uuid"
            if nmcli connection modify uuid "$uuid" ipv4.dns "$DNS_SERVERS" ipv4.ignore-auto-dns yes >/dev/null 2>&1; then
                nm_touch "$uuid" "$dev"; log "DNS: $DNS_SERVERS set on profile $uuid"
            fi
        done < <(nm_profiles)

        if warp_connected; then
            log "IPv6: WARP is connected, so IPv6 cannot be probed reliably. Left unchanged."
        else
            while read -r uuid dev kind; do
                method="$(nm_get "$uuid" ipv6.method)"
                case "$method" in auto|dhcp) ;; *) continue ;; esac
                if [ -z "$probed" ]; then
                    probed=yes
                    if ipv6_works; then log "IPv6: works on this network. Left enabled."; break; fi
                    broken=yes; log "IPv6: not working on this network. Disabling it on active profiles."
                fi
                if [ -n "$broken" ] && nmcli connection modify uuid "$uuid" ipv6.method disabled >/dev/null 2>&1; then
                    nm_touch "$uuid" "$dev"
                fi
            done < <(nm_profiles)
        fi
    elif systemctl is-active --quiet systemd-resolved 2>/dev/null; then
        mkdir -p /etc/systemd/resolved.conf.d
        printf '# Managed by Tux Store (cloudflare-warp-gaming-apt-id-1)\n[Resolve]\nDNS=%s\n' "$DNS_SERVERS" > "$RESOLVED_FILE"
        systemctl restart systemd-resolved 2>/dev/null || true
        log "DNS: set through systemd-resolved."
    else
        log "DNS: neither NetworkManager nor systemd-resolved is active. Left unchanged."
    fi
}

# ---- main --------------------------------------------------------------------
mkdir -p "$STATE_DIR"
if has_comp warp; then apply_warp; fi
if has_comp net_tuning; then apply_net_tuning; fi
if has_comp wifi_tuning; then apply_wifi_tuning; fi
if has_comp dns_ipv6; then apply_dns_ipv6; fi
state_save
log "Done."
