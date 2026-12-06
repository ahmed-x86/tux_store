#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-craft-anything-apt-id-1"
VERSION="${TUX_VAR_LATEST_VERSION:-}"

case "$VERSION" in
    ""|unknown)
        echo "Could not work out the latest Craft Anything version. Check your internet connection and try again."
        exit 1
        ;;
esac

case "$(uname -m)" in
    x86_64|amd64) ARCH="x86_64" ;;
    aarch64|arm64) ARCH="aarch64" ;;
    riscv64) ARCH="riscv64" ;;
    *) echo "Craft Anything has no official package for this architecture ($(uname -m))."; exit 1 ;;
esac

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"

FILE="craft-anything-${VERSION}-linux-${ARCH}.deb"
URL="https://github.com/storytold/craft-anything/releases/download/v${VERSION}/${FILE}"

curl -L --fail --retry 3 --progress-bar \
    -o "$BUILD_DIR/$FILE" \
    "$URL"

# sanity check: a real package is several MB, an error page is not
size="$(stat -c %s "$BUILD_DIR/$FILE" 2>/dev/null || echo 0)"
if [ "$size" -lt 1000000 ]; then
    echo "The downloaded file looks wrong ($size bytes)."
    exit 1
fi

# sanity check: it must be a Debian package with a readable name
name="$(dpkg-deb -f "$BUILD_DIR/$FILE" Package 2>/dev/null | head -n1 || true)"
if [ -z "$name" ]; then
    echo "The downloaded file is not a valid Debian package."
    exit 1
fi
