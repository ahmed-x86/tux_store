#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-misterdownloadmanager-apt-id-1"
PKG_FILE="$(ls "$BUILD_DIR"/*.deb 2>/dev/null | head -n1)"
[ -n "$PKG_FILE" ] || { echo "The downloaded package was not found."; exit 1; }
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y "$PKG_FILE"
