#!/bin/bash
set -e
BUILD_DIR="/tmp/tux-store-peazip-dnf-id-1"
VERSION="${TUX_VAR_LATEST_VERSION:-}"
if [ -z "$VERSION" ] || [ "$VERSION" = "unknown" ]; then
  VERSION="$(bash "$(dirname "$0")/latest-version.sh" 2>/dev/null)"
fi
case "$VERSION" in ""|unknown) echo "Could not work out the latest PeaZip version."; exit 1 ;; esac
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"
FILE="peazip-${VERSION}.LINUX.GTK2-1.x86_64.rpm"
URL="https://github.com/peazip/PeaZip/releases/download/${VERSION}/${FILE}"
curl -L --fail --retry 3 --progress-bar -o "$BUILD_DIR/$FILE" "$URL"
size="$(stat -c %s "$BUILD_DIR/$FILE" 2>/dev/null || echo 0)"
if [ "$size" -lt 1000000 ]; then echo "The downloaded file looks wrong ($size bytes)."; exit 1; fi
name="$(rpm -qp --qf '%{NAME}' "$BUILD_DIR/$FILE" 2>/dev/null || true)"
if [ -z "$name" ]; then echo "The downloaded file is not a valid RPM package."; exit 1; fi
