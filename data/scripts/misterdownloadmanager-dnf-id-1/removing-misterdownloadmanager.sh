#!/bin/bash
for p in $TUX_VAR_RECORDED_PACKAGES; do
    rpm -q "$p" >/dev/null 2>&1 || continue
    if ! dnf remove -y "$p"; then
        echo "Could not remove $p. Another package may depend on it."
        exit 1
    fi
done
rm -rf "/tmp/tux-store-misterdownloadmanager-dnf-id-1"
exit 0
