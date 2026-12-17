#!/bin/bash
# Prints the add-on's latest version as "<WARP package version>.<ADDON_REV>".
#  - <WARP package version>: latest cloudflare-warp version in Cloudflare's APT repo (or local cache).
#  - ADDON_REV: bump it whenever you change these scripts, so users get an "Update" button.
# Always exits 0 and never prints an empty line (the store uses it as the `version` command).
export LC_ALL=C
ADDON_REV="1"
PKG="cloudflare-warp"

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
    if command -v lsb_release >/dev/null 2>&1; then
        c="$(lsb_release -cs 2>/dev/null || true)"
        [ -n "$c" ] && candidates="$candidates $c"
    fi
    case " $id $like " in
        *" debian "*) candidates="$candidates trixie bookworm bullseye" ;;
        *)            candidates="$candidates noble jammy focal bookworm" ;;
    esac
    for c in $candidates; do
        if curl -fsIL --max-time 6 "https://pkg.cloudflareclient.com/dists/$c/Release" >/dev/null 2>&1; then
            printf '%s' "$c"
            return 0
        fi
    done
    return 1
}

w=""
if command -v curl >/dev/null 2>&1; then
    arch="$(dpkg --print-architecture 2>/dev/null || echo amd64)"
    codename="$(detect_codename || true)"
    if [ -n "$codename" ]; then
        pkgs_txt=""
        if command -v gzip >/dev/null 2>&1; then
            pkgs_txt="$(curl -fsSL --max-time 8 "https://pkg.cloudflareclient.com/dists/$codename/main/binary-$arch/Packages.gz" 2>/dev/null | gzip -dc 2>/dev/null || true)"
        fi
        [ -n "$pkgs_txt" ] || pkgs_txt="$(curl -fsSL --max-time 8 "https://pkg.cloudflareclient.com/dists/$codename/main/binary-$arch/Packages" 2>/dev/null || true)"
        if [ -n "$pkgs_txt" ]; then
            w="$(printf '%s\n' "$pkgs_txt" | awk -v pkg="$PKG" '
                /^Package:/ { in_pkg = ($2 == pkg) }
                in_pkg && /^Version:/ { print $2 }
            ' | sort -V | tail -n1 || true)"
        fi
    fi
fi
if [ -z "$w" ] && command -v apt-cache >/dev/null 2>&1; then
    cand="$(apt-cache policy "$PKG" 2>/dev/null | awk '/Candidate:/ {print $2; exit}' || true)"
    [ "$cand" = "(none)" ] || w="$cand"
fi
if [ -z "$w" ] && command -v dpkg-query >/dev/null 2>&1; then
    w="$(dpkg-query -W -f='${Status}\t${Version}\n' "$PKG" 2>/dev/null | awk -F'\t' '$1=="install ok installed" {print $2; exit}' || true)"
fi
w="$(printf '%s' "$w" | tr -d '[:space:]')"
printf '%s.%s\n' "${w:-0}" "$ADDON_REV"
