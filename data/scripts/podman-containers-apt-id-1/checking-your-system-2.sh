#!/bin/bash
for t in pkexec apt-get; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
[ ! -e /var/lib/dpkg/lock-frontend ] || { echo "apt is locked (/var/lib/dpkg/lock-frontend exists). Another package manager may be running."; exit 0; }
if [ "$TUX_VAR_PURGE" != "yes" ] && command -v podman >/dev/null 2>&1 && [ -n "$(podman ps -q 2>/dev/null)" ]; then
  echo "Some containers are still running. Stop them first (podman stop --all), then try again."
  exit 0
fi
echo ""
