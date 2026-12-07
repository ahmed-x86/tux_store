#!/bin/bash
[ "$(id -u)" -ne 0 ] || { echo "Tux Store is running as root. Start it as a normal user; it asks for the password only when needed."; exit 0; }
for t in pkexec apt-get dpkg-query; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
[ ! -e /var/lib/dpkg/lock-frontend ] || { echo "apt is locked (/var/lib/dpkg/lock-frontend exists). Another package manager may be running. Wait for it to finish, then try again."; exit 0; }
echo ""

if ! dpkg --print-foreign-architectures 2>/dev/null | grep -qx i386; then
  echo "32-bit package support is not enabled. Steam needs it. Enable it with: sudo dpkg --add-architecture i386; sudo apt update"
  exit 0
fi
if ! apt-cache show steam-installer >/dev/null 2>&1; then
  echo "Steam is not available in your repositories. On Ubuntu, enable the multiverse repository; on Debian, enable non-free and contrib."
  exit 0
fi
