#!/bin/bash
# One piece of the newest GitHub release: "tag", "asset" (download URL) or
# "size-mb" (asset size in MB, rounded up).
#
# Everything is cached under ~/.cache/tux-store/ahmed-x86/, so the first page
# open costs at most one HEAD (tag), one HTML page (asset) and one HEAD (size);
# every later open is instant. The tag expires after 5 minutes so a new release
# shows up quickly.
set -u

what="${1:-tag}"
owner_repo="ahmed-x86/CrabDisk"
app="crabdisk"
variant="arch"
asset_ext=".pkg.tar.zst"
asset_arch='x86_64|any'
kind_name="Arch Linux"

cache_dir="${XDG_CACHE_HOME:-$HOME/.cache}/tux-store/ahmed-x86"
cache="$cache_dir/$app-$variant-release"
mkdir -p -- "$cache_dir"

TAG=""; TAG_AT=0; ASSET=""; BYTES=""
[ -f "$cache" ] && . "$cache"
now=$(date +%s)
ttl=300

save() {
  printf 'TAG=%s\nTAG_AT=%s\nASSET=%s\nBYTES=%s\n' "$TAG" "$TAG_AT" "$ASSET" "$BYTES" > "$cache"
}

fetch_tag() {
  local loc
  loc=$(curl -sI --max-time 15 "https://github.com/$owner_repo/releases/latest" \
    | tr -d '\r' | awk 'tolower($1)=="location:" {print $2; exit}')
  case "$loc" in
    */releases/tag/*) TAG=${loc##*/} ;;
    *) TAG="" ;;
  esac
  if [ -z "$TAG" ]; then
    echo "Failed to fetch the latest release tag." >&2
    return 1
  fi
  ASSET=""; BYTES=""; TAG_AT=$now
  save
}

fetch_asset() {
  local html url
  html=$(curl -fsSL --max-time 60 \
    "https://github.com/$owner_repo/releases/expanded_assets/$TAG") || return 1
  url=$(printf '%s\n' "$html" \
    | grep -oE "href=\"[^\"]+${asset_ext//./\\.}\"" \
    | sed 's/^href="//; s/"$//' \
    | grep -E "$asset_arch" | head -n1)
  if [ -z "$url" ]; then
    echo "This release has no $kind_name package ($asset_ext)." >&2
    return 1
  fi
  case "$url" in
    http*) ;;
    *) url="https://github.com$url" ;;
  esac
  ASSET=$url; BYTES=""
  save
}

fetch_bytes() {
  local len
  len=$(curl -sIL --max-time 30 "$ASSET" \
    | tr -d '\r' | awk 'tolower($1)=="content-length:" {v=$2} END {print v}')
  case "$len" in
    ''|*[!0-9]*) return 1 ;;
  esac
  BYTES=$len
  save
}

if [ -z "$TAG" ] || [ $((now - TAG_AT)) -ge $ttl ]; then
  fetch_tag || exit 1
fi

case "$what" in
  tag)
    echo "$TAG"
    ;;
  asset)
    [ -n "$ASSET" ] || fetch_asset || exit 1
    echo "$ASSET"
    ;;
  size-mb)
    [ -n "$ASSET" ] || fetch_asset || exit 1
    [ -n "$BYTES" ] || fetch_bytes || exit 1
    echo $(( (BYTES + 1048575) / 1048576 ))
    ;;
  *)
    echo "Unknown request: $what" >&2
    exit 2
    ;;
esac
