#!/bin/bash
[ "$(id -u)" -ne 0 ] || { echo "Tux Store is running as root. Start it as a normal user; it asks for the password only when needed."; exit 0; }
for t in pkexec dnf rpm; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
if command -v pgrep >/dev/null 2>&1 && { pgrep -x dnf >/dev/null 2>&1 || pgrep -x dnf5 >/dev/null 2>&1; }; then
  echo "dnf is already running. Another package manager may be running. Wait for it to finish, then try again."
  exit 0
fi
echo ""

if ! dnf repoquery -q --qf '%{name}' steam 2>/dev/null | grep -qx steam; then
  echo "Steam is not available. Enable RPM Fusion nonfree first: sudo dnf install https://mirrors.rpmfusion.org/nonfree/fedora/rpmfusion-nonfree-release-$(rpm -E %fedora).noarch.rpm"
  exit 0
fi
