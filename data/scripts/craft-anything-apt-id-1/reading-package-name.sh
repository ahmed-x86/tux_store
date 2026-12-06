#!/bin/bash
# Prints the real package name stored inside the downloaded .deb file.
BUILD_DIR="/tmp/tux-store-craft-anything-apt-id-1"
PKG_FILE="$(ls "$BUILD_DIR"/*.deb 2>/dev/null | head -n1)"
if [ -z "$PKG_FILE" ]; then
    echo "The downloaded package was not found." >&2
    exit 1
fi

name="$(dpkg-deb -f "$PKG_FILE" Package 2>/dev/null | head -n1)"
if [ -z "$name" ]; then
    echo "Could not read the package name from $PKG_FILE." >&2
    exit 1
fi
printf '%s\n' "$name"
