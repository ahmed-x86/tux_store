#!/bin/bash
# Print the latest Paper version.
# The file name behind the official download redirect is the reliable source;
# the first "x.y.z" on the downloads page is only a fallback.
final="$(curl -fsSIL -o /dev/null -w '%{url_effective}' --max-time 15 \
    "https://download.paper.design/linux/appImage/x64" 2>/dev/null)"
v="$(basename "${final%%\?*}" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -n1)"

if [ -z "$v" ]; then
    v="$(curl -fsSL --max-time 15 "https://paper.design/downloads" 2>/dev/null \
        | grep -oE 'v?[0-9]+\.[0-9]+\.[0-9]+' | head -n1 | tr -d v)"
fi

printf '%s\n' "${v:-unknown}"
