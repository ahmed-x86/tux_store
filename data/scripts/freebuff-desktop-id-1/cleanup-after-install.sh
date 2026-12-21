#!/bin/bash
# Remove the build folder after a successful install.

set -uo pipefail

rm -rf "$HOME/.cache/freebuff-desktop-build"
echo "Build folder removed."

# Let KDE Plasma see the new menu entry and icon right away.
if command -v kbuildsycoca6 >/dev/null 2>&1; then
  kbuildsycoca6 >/dev/null 2>&1 || true
fi
