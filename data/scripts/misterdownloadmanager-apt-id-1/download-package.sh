#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-misterdownloadmanager-apt-id-1"
REPO="anefzaoui/misterdownloadmanager"
VERSION="${TUX_VAR_LATEST_VERSION:-}"

case "$VERSION" in
    ""|unknown)
        echo "Could not work out the latest Mister Download Manager version. Check your internet connection and try again."
        exit 1
        ;;
esac

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"

FILE="MisterDownloadManager-${VERSION}-linux-x86_64.deb"
URL="https://github.com/${REPO}/releases/download/v${VERSION}/${FILE}"

curl -L --fail --retry 3 --progress-bar -o "$BUILD_DIR/$FILE" "$URL"

size="$(stat -c %s "$BUILD_DIR/$FILE" 2>/dev/null || echo 0)"
if [ "$size" -lt 1000000 ]; then
    echo "The downloaded file looks wrong ($size bytes)."
    exit 1
fi
name="$(dpkg-deb -f "$BUILD_DIR/$FILE" Package 2>/dev/null | head -n1 || true)"
if [ -z "$name" ]; then
    echo "The downloaded file is not a valid Debian package."
    exit 1
fi
