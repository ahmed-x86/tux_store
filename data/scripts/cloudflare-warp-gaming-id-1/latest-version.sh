#!/bin/bash
# Prints the add-on's latest version as "<WARP package version>.<ADDON_REV>".
#  - <WARP package version>: what pacman would install (repo first, then the AUR).
#  - ADDON_REV: bump it whenever you change these scripts, so users get an "Update" button.
# Always exits 0 and never prints an empty line (the store uses it as the `version` command).
export LC_ALL=C
ADDON_REV="1"
PKG="cloudflare-warp-bin"

w=""
if command -v pacman >/dev/null 2>&1; then
    w="$(pacman -Si "$PKG" 2>/dev/null | awk -F': ' '/^Version/ {print $2; exit}' || true)"
fi
if [ -z "$w" ] && command -v curl >/dev/null 2>&1; then
    w="$(curl -fsSL --max-time 8 "https://aur.archlinux.org/rpc/?v=5&type=info&arg%5B%5D=$PKG" 2>/dev/null \
        | grep -oE '"Version":"[^"]+"' | head -n1 | cut -d'"' -f4 || true)"
fi
if [ -z "$w" ] && command -v pacman >/dev/null 2>&1; then
    w="$(pacman -Q "$PKG" 2>/dev/null | awk '{print $2}' || true)"
fi
w="$(printf '%s' "$w" | tr -d '[:space:]')"
printf '%s.%s\n' "${w:-0}" "$ADDON_REV"
