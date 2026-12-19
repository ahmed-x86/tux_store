#!/bin/bash
# Prints the version written inside the downloaded .deb.
set -euo pipefail

file="${TUX_VAR_PKG_FILE:?}"
ver=$(dpkg-deb -f "$file" Version)
[ -n "$ver" ] || { echo "The downloaded file is not a valid Debian package." >&2; exit 1; }
echo "$ver"
