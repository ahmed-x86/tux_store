#!/bin/bash
# Prints pkgver-pkgrel (for example 0.3.0-1) from the downloaded package.
set -euo pipefail

file="${TUX_VAR_PKG_FILE:?}"
ver=$(bsdtar -xOf "$file" .PKGINFO | sed -n 's/^pkgver = //p' | head -n1)
[ -n "$ver" ] || { echo "The downloaded file is not a valid Arch package." >&2; exit 1; }
echo "$ver"
