#!/bin/bash
# apt-cache "Installed-Size:" is in KiB; print the total rounded up to whole MB.
total=0
for p in fonts-dejavu fonts-liberation fonts-noto-core fonts-noto-color-emoji; do
  v=$(apt-cache show "$p" 2>/dev/null | awk '/^Installed-Size:/ {print $2; exit}')
  case "$v" in ''|*[!0-9]*) continue ;; *) total=$((total + v)) ;; esac
done
printf '%d\n' $(( (total + 1023) / 1024 ))
