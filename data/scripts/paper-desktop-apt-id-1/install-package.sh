#!/bin/bash
set -e
# Runs as root: find the folder of the user who started the store.
user_home="$(getent passwd "${PKEXEC_UID:?run this through pkexec}" | cut -d: -f6)"
BUILD_DIR="$user_home/.cache/tux-store-paper-desktop-apt-id-1"
PKG_FILE="$(ls "$BUILD_DIR"/*.deb 2>/dev/null | head -n1)"
[ -n "$PKG_FILE" ] || { echo "The downloaded package was not found."; exit 1; }
export DEBIAN_FRONTEND=noninteractive
# A broken third-party repository must not block the install.
apt-get -o DPkg::Lock::Timeout=180 update || true
apt-get -o DPkg::Lock::Timeout=180 install -y "$PKG_FILE"
