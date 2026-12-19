#!/bin/bash
# Creates the cache folder and prints the absolute path of the downloaded package.
set -euo pipefail

dir="${XDG_CACHE_HOME:-$HOME/.cache}/tux-store/ahmed-x86"
mkdir -p -- "$dir"
echo "$dir/crabdisk.pkg.tar.zst"
