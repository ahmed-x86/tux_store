#!/bin/bash
# Prints the package name written inside the downloaded .rpm.
set -euo pipefail

file="${TUX_VAR_PKG_FILE:?}"
name=$(rpm -qp --qf '%{NAME}' "$file" 2>/dev/null)
[ -n "$name" ] || { echo "The downloaded file is not a valid RPM package." >&2; exit 1; }
echo "$name"
