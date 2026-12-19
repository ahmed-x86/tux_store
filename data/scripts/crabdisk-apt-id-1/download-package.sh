#!/bin/bash
# Downloads the resolved Arch package. curl -# prints NN% so the bar moves.
set -euo pipefail

url="${TUX_VAR_ASSET_URL:?}"
file="${TUX_VAR_PKG_FILE:?}"
mkdir -p -- "$(dirname -- "$file")"
curl -fL --retry 3 --retry-delay 2 --connect-timeout 20 -# -o "$file" "$url"
