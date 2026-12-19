#!/bin/bash
# Prints the package name written inside the downloaded .deb.
set -euo pipefail

file="${TUX_VAR_PKG_FILE:?}"
name=$(dpkg-deb -f "$file" Package)
[ -n "$name" ] || { echo "The downloaded file is not a valid Debian package." >&2; exit 1; }
echo "$name"
