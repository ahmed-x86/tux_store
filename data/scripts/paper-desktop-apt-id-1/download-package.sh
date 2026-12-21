#!/bin/bash
set -e
BUILD_DIR="$HOME/.cache/tux-store-paper-desktop-apt-id-1"
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"
curl -L --fail --retry 3 --progress-bar -o "$BUILD_DIR/paper-desktop.deb" "https://download.paper.design/linux/deb/x64"
size="$(stat -c %s "$BUILD_DIR/paper-desktop.deb" 2>/dev/null || echo 0)"
if [ "$size" -lt 10000000 ]; then
    echo "The downloaded file looks wrong ($size bytes)."
    exit 1
fi
name="$(dpkg-deb -f "$BUILD_DIR/paper-desktop.deb" Package 2>/dev/null | head -n1 || true)"
if [ -z "$name" ]; then
    echo "The downloaded file is not a valid Debian package."
    exit 1
fi
