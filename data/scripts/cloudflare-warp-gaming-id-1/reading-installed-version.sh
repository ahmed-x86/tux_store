#!/bin/bash
case " ${TUX_VAR_COMPONENTS:-} " in
    *" warp "*)
        command -v warp-cli >/dev/null 2>&1 || exit 0
        if command -v pacman >/dev/null 2>&1; then
            v="$(pacman -Q cloudflare-warp-bin 2>/dev/null | awk '{print $2}' | cut -d- -f1)"
        elif command -v dpkg-query >/dev/null 2>&1; then
            v="$(dpkg-query -W -f='${Version}' cloudflare-warp 2>/dev/null | head -n1 | cut -d- -f1)"
        elif command -v rpm >/dev/null 2>&1; then
            v="$(rpm -q --qf '%{VERSION}' cloudflare-warp 2>/dev/null || true)"
        fi
        if [ -z "$v" ]; then
            v="$(warp-cli --version 2>/dev/null | awk '{print $NF}')"
        fi
        printf '%s\n' "${v:-installed}"
        exit 0
        ;;
esac

if [ -f /etc/sysctl.d/99-tux-gaming-net.conf ] || [ -f /etc/modprobe.d/99-tux-gaming-iwlwifi.conf ] || [ -f /etc/NetworkManager/conf.d/99-tux-gaming-wifi-powersave.conf ] || [ -f /etc/tux-store-cloudflare-warp-gaming.state ]; then
    echo "1.0"
fi
exit 0
