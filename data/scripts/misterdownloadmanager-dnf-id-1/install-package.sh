#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-misterdownloadmanager-dnf-id-1"
PKG_FILE="$(ls "$BUILD_DIR"/*.rpm 2>/dev/null | head -n1)"
[ -n "$PKG_FILE" ] || { echo "The downloaded package was not found."; exit 1; }
dnf install -y "$PKG_FILE"
