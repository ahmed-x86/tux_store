#!/bin/bash
for t in pkexec dnf rpm; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
if command -v pgrep >/dev/null 2>&1 && { pgrep -x dnf >/dev/null 2>&1 || pgrep -x dnf5 >/dev/null 2>&1; }; then
  echo "dnf is already running. Another package manager may be running."
  exit 0
fi
if [ "$TUX_VAR_PURGE" != "yes" ] && command -v podman >/dev/null 2>&1 && [ -n "$(podman ps -q 2>/dev/null)" ]; then
  echo "Some containers are still running. Stop them first (podman stop --all), then try again."
  exit 0
fi
echo ""
