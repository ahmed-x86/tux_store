#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-craft-anything-apt-id-1"

PKG_FILE="$(ls "$BUILD_DIR"/*.deb 2>/dev/null | head -n1)"
if [ -z "$PKG_FILE" ]; then
    echo "The downloaded package was not found."
    exit 1
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y "$PKG_FILE"
