#!/bin/bash
final="$(curl -sIL -o /dev/null -w '%{url_effective}' --max-time 20 "https://github.com/peazip/PeaZip/releases/latest" 2>/dev/null)"
tag="$(basename "${final:-}")"
tag="${tag#v}"
if ! printf '%s' "$tag" | grep -Eq '^[0-9]+(\.[0-9]+)+$'; then
    tag="$(curl -fsSL --max-time 20 "https://api.github.com/repos/peazip/PeaZip/releases/latest" 2>/dev/null | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"[^"]*"' | head -n1 | sed 's/.*"tag_name"[[:space:]]*:[[:space:]]*"//; s/"$//')"
    tag="${tag#v}"
fi
if ! printf '%s' "$tag" | grep -Eq '^[0-9]+(\.[0-9]+)+$'; then tag="unknown"; fi
printf '%s\n' "$tag"
