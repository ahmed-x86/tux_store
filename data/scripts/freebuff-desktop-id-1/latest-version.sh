#!/bin/bash
# Print the newest Freebuff desktop version.
# freebuff.com redirects its Linux download to the GitHub release of the latest
# desktop build, so this never depends on the GitHub API rate limit.

set -uo pipefail

target=$(curl -fsSI -m 30 -o /dev/null -w '%{redirect_url}' \
  'https://freebuff.com/api/desktop/download/linux' 2>/dev/null) || true

v=$(printf '%s' "${target:-}" | sed -nE 's#.*freebuff-desktop-v([0-9.]+)/.*#\1#p')

if [ -z "${v:-}" ]; then
  echo "Cannot read the latest version from freebuff.com." >&2
  exit 1
fi

echo "$v"
