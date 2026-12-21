#!/bin/bash
set -e
# Runs as root: find the folder of the user who started the store.
user_home="$(getent passwd "${PKEXEC_UID:?run this through pkexec}" | cut -d: -f6)"
BUILD_DIR="$user_home/.cache/tux-store-paper-desktop-id-1"

PKG_FILE="$(ls "$BUILD_DIR"/paper-desktop-*-x86_64.pkg.tar.zst 2>/dev/null | head -n1)"
if [ -z "$PKG_FILE" ]; then
    echo "The built package was not found."
    exit 1
fi

pacman -U --noconfirm "$PKG_FILE"
