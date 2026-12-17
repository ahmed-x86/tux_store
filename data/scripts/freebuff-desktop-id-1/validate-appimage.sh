#!/bin/bash
# The validate script of the AppImage path_picker: the picked file must really
# be an AppImage, not just any file renamed to .AppImage.
# Usage: validate-appimage.sh <path>
set -uo pipefail

f="${1:-${TUX_VAR_APPIMAGE_FILE:-}}"
if [ ! -f "$f" ]; then
  echo "That file does not exist."
  exit 1
fi

# An AppImage is an ELF file whose bytes 8-9 are "AI" (AppImage magic).
sig="$(dd if="$f" bs=1 skip=8 count=2 2>/dev/null || true)"
if [ "$sig" != "AI" ]; then
  echo "That file is not an AppImage (its header is different)."
  exit 1
fi

exit 0
