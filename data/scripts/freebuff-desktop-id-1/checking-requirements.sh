#!/bin/bash
# Print a reason and exit 0 when something is missing: the JSON shows that text.
# TUX_VAR_METHOD: "download" (the store fetches the AppImage) or "local" (the user has it).

set -uo pipefail

method="${TUX_VAR_METHOD:-download}"
miss=""
for c in makepkg fakeroot pacman; do
  command -v "$c" >/dev/null 2>&1 || miss="$miss $c"
done
if [ "$method" = "download" ]; then
  command -v curl >/dev/null 2>&1 || miss="$miss curl"
fi
if [ -n "$miss" ]; then
  echo "Missing:$miss. Install the build tools first: sudo pacman -S --needed base-devel curl"
  exit 0
fi

if [ "$(id -u)" -eq 0 ]; then
  echo "Start Tux Store as your normal user, not as root. The build must not run as root."
  exit 0
fi

if [ "$method" = "download" ]; then
  if ! curl -fsS -m 15 -o /dev/null -I https://freebuff.com/api/desktop/download/linux 2>/dev/null; then
    echo "No connection to freebuff.com. Either check your connection, or choose “I already have the AppImage”."
    exit 0
  fi
fi

# The AppImage is wrapped, not unpacked: about 1 GB is enough for the copy
# plus the package that makepkg compresses.
avail=$(df -Pk "$HOME" | awk 'NR==2 {print $4}')
if [ "${avail:-0}" -lt 900000 ]; then
  echo "Freebuff needs about 900 MB free in $HOME for the build."
  exit 0
fi

# A copy of the downloaded AppImage is kept in the folder the user chose.
if [ -n "${TUX_VAR_SAVE_DIR:-}" ]; then
  dir="$TUX_VAR_SAVE_DIR"
  case "$dir" in
    "~") dir="$HOME" ;;
    "~/"*) dir="$HOME/${dir#\~/}" ;;
  esac
  while [ ! -d "$dir" ] && [ "$dir" != "/" ]; do dir="$(dirname "$dir")"; done
  avail=$(df -Pk "$dir" | awk 'NR==2 {print $4}')
  if [ "${avail:-0}" -lt 300000 ]; then
    echo "The folder chosen for the saved AppImage copy needs about 300 MB free."
    exit 0
  fi
fi

exit 0
