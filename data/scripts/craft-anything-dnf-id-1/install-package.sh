#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-craft-anything-dnf-id-1"

PKG_FILE="$(ls "$BUILD_DIR"/*.rpm 2>/dev/null | head -n1)"
if [ -z "$PKG_FILE" ]; then
    echo "The downloaded package was not found."
    exit 1
fi

dnf install -y "$PKG_FILE"
