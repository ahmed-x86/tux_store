#!/bin/bash
# Prints a message when something is missing; an empty line means "ready".
[ "$(id -u)" -ne 0 ] || { echo "Tux Store is running as root. Start it as a normal user; it asks for the password only when needed."; exit 0; }
for t in pkexec apt-get dpkg-query dpkg-deb curl; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
case "$(uname -m)" in
  x86_64|amd64|aarch64|arm64|riscv64) ;;
  *) echo "Craft Anything has no official package for this architecture ($(uname -m))."; exit 0 ;;
esac
[ ! -e /var/lib/dpkg/lock-frontend ] || { echo "apt is locked (/var/lib/dpkg/lock-frontend exists). Another package manager may be running. Wait for it to finish, then try again."; exit 0; }
echo ""
