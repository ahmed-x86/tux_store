#!/bin/bash
# Print a reason and exit 0 when something is missing: the JSON shows that text.

set -uo pipefail

miss=""
for c in curl makepkg fakeroot pacman; do
  command -v "$c" >/dev/null 2>&1 || miss="$miss $c"
done
if [ -n "$miss" ]; then
  echo "Missing:$miss. Install the build tools first: sudo pacman -S --needed base-devel curl"
  exit 0
fi

if [ "$(id -u)" -eq 0 ]; then
  echo "Start Tux Store as your normal user, not as root. The build must not run as root."
  exit 0
fi

if ! curl -fsS -m 15 -o /dev/null -I https://freebuff.com/api/desktop/download/linux 2>/dev/null; then
  echo "No connection to freebuff.com. The AppImage is downloaded from there and from github.com."
  exit 0
fi

avail=$(df -Pk "$HOME" | awk 'NR==2 {print $4}')
if [ "${avail:-0}" -lt 1700000 ]; then
  echo "Freebuff needs about 1.7 GB free in $HOME for the download and the build."
  exit 0
fi
