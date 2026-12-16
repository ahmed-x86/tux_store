#!/bin/bash
# Remove the build folder after a successful install.

set -uo pipefail

rm -rf "$HOME/.cache/freebuff-desktop-build"
echo "Build folder removed."
