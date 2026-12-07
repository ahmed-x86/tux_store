#!/bin/bash
export DEBIAN_FRONTEND=noninteractive
for p in $TUX_VAR_RECORDED_PACKAGES; do
    dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed" || continue
    if ! apt-get remove -y "$p"; then
        echo "Could not remove $p. Another package may depend on it."
        exit 1
    fi
done
rm -rf "/tmp/tux-store-misterdownloadmanager-apt-id-1"
exit 0
