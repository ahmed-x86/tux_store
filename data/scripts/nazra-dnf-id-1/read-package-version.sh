#!/bin/bash
# Prints version-release written inside the downloaded .rpm.
set -euo pipefail

file="${TUX_VAR_PKG_FILE:?}"
ver=$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$file" 2>/dev/null)
[ -n "$ver" ] || { echo "The downloaded file is not a valid RPM package." >&2; exit 1; }
echo "$ver"
