#!/bin/bash
# Prints the package name written inside the downloaded .pkg.tar.zst.
set -euo pipefail

file="${TUX_VAR_PKG_FILE:?}"
name=$(bsdtar -xOf "$file" .PKGINFO | sed -n 's/^pkgname = //p' | head -n1)
[ -n "$name" ] || { echo "The downloaded file is not a valid Arch package." >&2; exit 1; }
echo "$name"
