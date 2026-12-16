#!/bin/bash
# Print the installed version, or nothing when the package is not installed.

set -uo pipefail

v=$(pacman -Q freebuff-desktop 2>/dev/null | awk '{print $2}')
echo "${v:-}"
