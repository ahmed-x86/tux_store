#!/bin/bash
for t in pkexec apt-get dpkg-query dpkg-deb; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
[ ! -e /var/lib/dpkg/lock-frontend ] || { echo "apt is locked (/var/lib/dpkg/lock-frontend exists). Another package manager may be running. Wait for it to finish, then try again."; exit 0; }
echo ""
