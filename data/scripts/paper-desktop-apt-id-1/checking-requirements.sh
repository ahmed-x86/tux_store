#!/bin/bash
# No lock check here: /var/lib/dpkg/lock-frontend always exists, even when apt is
# idle. apt-get itself waits for the lock (DPkg::Lock::Timeout).
for t in curl pkexec apt-get dpkg-query dpkg-deb; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
exit 0
