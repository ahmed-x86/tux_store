#!/bin/bash
# Print a pacman version for a local AppImage: the version written in its file
# name (Freebuff-1.2.3-linux-x86_64.AppImage), or "local" when there is none.
set -uo pipefail

f="${1:-${TUX_VAR_APPIMAGE_FILE:-}}"
name="$(basename -- "$f" 2>/dev/null || true)"
v="$(printf '%s' "$name" | grep -oE '[0-9]+(\.[0-9]+)+' | head -n1 || true)"
printf '%s\n' "${v:-local}"
