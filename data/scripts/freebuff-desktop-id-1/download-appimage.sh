#!/bin/bash
# Download the latest official Freebuff AppImage into the build folder.
# The version comes from the freebuff.com download redirect: no GitHub API.

set -euo pipefail

work="$HOME/.cache/freebuff-desktop-build"

# Remove files left by the older user-level version of this add-on.
rm -rf "$HOME/.local/share/freebuff-desktop"
rm -f "$HOME/.local/bin/freebuff"
rm -f "$HOME/.local/share/applications/freebuff-desktop.desktop"
rm -f "$HOME/.local/share/icons/hicolor/512x512/apps/freebuff.png"

rm -rf "$work"
mkdir -p "$work"

echo "Looking for the latest Freebuff version…"
target=$(curl -fsSI -m 30 -o /dev/null -w '%{redirect_url}' \
  'https://freebuff.com/api/desktop/download/linux') || true

ver=$(printf '%s' "${target:-}" | sed -nE 's#.*freebuff-desktop-v([0-9.]+)/.*#\1#p')
if [ -z "${ver:-}" ]; then
  echo "Cannot read the latest version from freebuff.com."
  exit 1
fi

tagdir="${target%/*}"
url="$tagdir/Freebuff-${ver}-linux-x86_64.AppImage"

# One small request first, so a missing asset fails fast.
curl -fsSL -m 40 -o /dev/null -r 0-0 "$url" || {
  echo "The AppImage for $ver is not available: $url"
  exit 1
}

echo "Downloading Freebuff $ver…"
cd "$work"
curl -fL --retry 3 -# -o Freebuff.AppImage "$url"
printf '%s\n' "Freebuff-${ver}-linux-x86_64.AppImage" > asset-name

echo "TUX_PROGRESS=45"
