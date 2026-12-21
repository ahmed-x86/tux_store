#!/bin/bash
set -e
BUILD_DIR="$HOME/.cache/tux-store-paper-desktop-id-1"

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"

curl -L --fail --retry 3 --progress-bar \
    -o "$BUILD_DIR/paper-desktop.AppImage" \
    "https://download.paper.design/linux/appImage/x64"

# An AppImage carries "AI" at bytes 8-9: refuse an error page or a broken file.
if [ "$(dd if="$BUILD_DIR/paper-desktop.AppImage" bs=1 skip=8 count=2 2>/dev/null)" != "AI" ]; then
    echo "The downloaded file is not an AppImage."
    exit 1
fi

chmod +x "$BUILD_DIR/paper-desktop.AppImage"
