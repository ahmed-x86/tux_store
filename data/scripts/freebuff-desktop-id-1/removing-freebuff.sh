#!/bin/bash
# Runs as root through pkexec. Removes only the freebuff-desktop package.

set -euo pipefail

if pacman -Qq freebuff-desktop >/dev/null 2>&1; then
  pacman -Rns --noconfirm freebuff-desktop
else
  echo "Freebuff is not installed."
fi
