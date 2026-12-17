#!/bin/bash
# Prints the add-on's latest version as "<WARP package version>.<ADDON_REV>".
#  - <WARP package version>: latest cloudflare-warp version in Cloudflare's RPM repo (or local cache).
#  - ADDON_REV: bump it whenever you change these scripts, so users get an "Update" button.
# Always exits 0 and never prints an empty line (the store uses it as the `version` command).
export LC_ALL=C
ADDON_REV="1"
PKG="cloudflare-warp"

w=""
if command -v curl >/dev/null 2>&1; then
    repomd="$(curl -fsSL --max-time 8 "https://pkg.cloudflareclient.com/rpm/repodata/repomd.xml" 2>/dev/null || true)"
    if [ -n "$repomd" ]; then
        prim_href="$(printf '%s\n' "$repomd" | sed -nE 's/.*href="([^"]*primary\.xml[^"]*)".*/\1/p' | head -n1)"
        if [ -n "$prim_href" ]; then
            prim_url="https://pkg.cloudflareclient.com/rpm/${prim_href#./}"
            prim_xml=""
            case "$prim_href" in
                *.gz)  command -v gzip >/dev/null 2>&1 && prim_xml="$(curl -fsSL --max-time 12 "$prim_url" 2>/dev/null | gzip -dc 2>/dev/null || true)" ;;
                *.zst) command -v zstd >/dev/null 2>&1 && prim_xml="$(curl -fsSL --max-time 12 "$prim_url" 2>/dev/null | zstd -dc 2>/dev/null || true)" ;;
                *.xz)  command -v xz >/dev/null 2>&1 && prim_xml="$(curl -fsSL --max-time 12 "$prim_url" 2>/dev/null | xz -dc 2>/dev/null || true)" ;;
                *)     prim_xml="$(curl -fsSL --max-time 12 "$prim_url" 2>/dev/null || true)" ;;
            esac
            if [ -n "$prim_xml" ]; then
                arch="$(uname -m 2>/dev/null || echo x86_64)"
                blocks="$(printf '%s\n' "$prim_xml" | tr '\n' ' ' | sed 's/<package /\n<package /g' | grep "<name>$PKG</name>" || true)"
                if printf '%s\n' "$blocks" | grep -q "<arch>$arch</arch>"; then
                    blocks="$(printf '%s\n' "$blocks" | grep "<arch>$arch</arch>")"
                fi
                w="$(printf '%s\n' "$blocks" | while IFS= read -r line; do
                    ver="$(printf '%s' "$line" | sed -nE 's/.*<version[^>]*ver="([^"]+)".*/\1/p')"
                    rel="$(printf '%s' "$line" | sed -nE 's/.*<version[^>]*rel="([^"]+)".*/\1/p')"
                    [ -n "$ver" ] && printf '%s\n' "${ver}${rel:+-$rel}"
                done | sort -V | tail -n1 || true)"
            fi
        fi
    fi
fi
if [ -z "$w" ] && command -v dnf >/dev/null 2>&1; then
    w="$(dnf -q repoquery --latest-limit=1 --qf '%{version}-%{release}' "$PKG" 2>/dev/null | head -n1 || true)"
fi
if [ -z "$w" ] && command -v rpm >/dev/null 2>&1; then
    w="$(rpm -q --qf '%{VERSION}-%{RELEASE}\n' "$PKG" 2>/dev/null | head -n1 || true)"
fi
w="$(printf '%s' "$w" | tr -d '[:space:]')"
printf '%s.%s\n' "${w:-0}" "$ADDON_REV"
