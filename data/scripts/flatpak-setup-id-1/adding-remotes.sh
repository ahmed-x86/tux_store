#!/bin/bash
set -e
for r in ${TUX_VAR_REMOTES:-}; do
  case "$r" in
    flathub) url="https://dl.flathub.org/repo/flathub.flatpakrepo" ;;
    cosmic)  url="https://apt.pop-os.org/cosmic/cosmic.flatpakrepo" ;;
    *) echo "Unknown Flatpak remote: $r"; exit 1 ;;
  esac
  flatpak remote-add --if-not-exists --user "$r" "$url"
done
