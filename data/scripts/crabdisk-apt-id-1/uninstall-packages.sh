#!/bin/bash
# Removes only the recorded packages that are still installed. Runs as root.
set -euo pipefail

inst=""
for p in ${TUX_VAR_RECORDED_PACKAGES:-}; do
  if dpkg -s "$p" >/dev/null 2>&1; then
    inst="$inst $p"
  fi
done
if [ -n "$inst" ]; then
  DEBIAN_FRONTEND=noninteractive apt-get purge -y $inst
else
  echo "Nothing to remove: the package is not installed."
fi
