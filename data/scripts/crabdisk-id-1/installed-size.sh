#!/bin/bash
# Prints the installed size in MB when the package is installed, nothing otherwise.
set -u

pkg="crabdisk"
pacman -Qq "$pkg" >/dev/null 2>&1 || exit 0
line=$(pacman -Qi "$pkg" | awk -F': ' '/^Installed Size/ {print $2; exit}')
printf '%s\n' "$line" | awk '{
  v=$1; u=$2;
  if (u == "KiB") v/=1024; else if (u == "GiB") v*=1024;
  if (v != "") printf "%.0f\n", v
}'
