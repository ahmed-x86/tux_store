#!/bin/bash
# Print a reason and exit 0 when something is wrong: the JSON shows that text.
missing=""
for c in curl makepkg fakeroot pacman; do
    command -v "$c" >/dev/null 2>&1 || missing="$missing $c"
done
if [ -n "$missing" ]; then
    echo "Missing required tools:$missing. Install them with: sudo pacman -S --needed base-devel curl"
    exit 0
fi
if [ "$(id -u)" -eq 0 ]; then
    echo "Start Tux Store as your normal user. The package must not be built as root."
    exit 0
fi
avail="$(df -Pk "$HOME" | awk 'NR==2 {print $4}')"
if [ "${avail:-0}" -lt 800000 ]; then
    echo "Paper needs about 800 MB free in $HOME for the download and the build."
fi
exit 0
