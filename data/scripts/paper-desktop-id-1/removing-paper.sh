#!/bin/bash
# A failed removal must fail the script, or the store would forget an app that
# is still installed.
set -e
inst=""
for p in $TUX_VAR_RECORDED_PACKAGES; do
    if pacman -Qq "$p" >/dev/null 2>&1; then inst="$inst $p"; fi
done
if [ -n "$inst" ]; then
    pacman -Rns --noconfirm $inst
fi
