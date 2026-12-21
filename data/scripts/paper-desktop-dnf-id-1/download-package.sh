#!/bin/bash
set -e
BUILD_DIR="$HOME/.cache/tux-store-paper-desktop-dnf-id-1"
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"
curl -L --fail --retry 3 --progress-bar -o "$BUILD_DIR/paper-desktop.rpm" "https://download.paper.design/linux/rpm/x64"
size="$(stat -c %s "$BUILD_DIR/paper-desktop.rpm" 2>/dev/null || echo 0)"
if [ "$size" -lt 10000000 ]; then
    echo "The downloaded file looks wrong ($size bytes)."
    exit 1
fi
name="$(rpm -qp --qf '%{NAME}' "$BUILD_DIR/paper-desktop.rpm" 2>/dev/null || true)"
if [ -z "$name" ]; then
    echo "The downloaded file is not a valid RPM package."
    exit 1
fi
