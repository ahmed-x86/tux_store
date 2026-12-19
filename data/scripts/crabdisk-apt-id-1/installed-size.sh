#!/bin/bash
# Prints the installed size in MB when the package is installed, nothing otherwise.
set -u

pkg="crabdisk"
dpkg -s "$pkg" >/dev/null 2>&1 || exit 0
kb=$(dpkg-query -W -f='${Installed-Size}' "$pkg" 2>/dev/null)
case "$kb" in
  ''|*[!0-9]*) exit 0 ;;
esac
echo $(( (kb + 1023) / 1024 ))
