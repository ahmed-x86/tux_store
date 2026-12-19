#!/bin/bash
# Prints the installed size in MB when the package is installed, nothing otherwise.
set -u

pkg="crabdisk"
rpm -q "$pkg" >/dev/null 2>&1 || exit 0
b=$(rpm -q --qf '%{SIZE}' "$pkg" 2>/dev/null)
case "$b" in
  ''|*[!0-9]*) exit 0 ;;
esac
echo $(( (b + 1048575) / 1048576 ))
