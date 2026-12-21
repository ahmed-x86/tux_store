#!/bin/bash
rm -rf "$HOME/.cache/tux-store-paper-desktop-apt-id-1"
# Let KDE Plasma see the new menu entry right away (does nothing elsewhere).
if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca6 >/dev/null 2>&1 || true
fi
exit 0
