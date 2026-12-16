#!/bin/bash
# Runs as root through pkexec. $1 is the package built in the step before.

set -euo pipefail

pkg="${1:-}"
if [ -z "$pkg" ]; then
  echo "No package path was given."
  exit 1
fi

if [ ! -f "$pkg" ]; then
  echo "The package is missing: $pkg"
  exit 1
fi

case "$pkg" in
  *.pkg.tar.zst) ;;
  *) echo "Not a pacman package: $pkg"; exit 1 ;;
esac

pacman -U --noconfirm "$pkg"
echo "TUX_PROGRESS=98"
