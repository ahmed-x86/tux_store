#!/bin/bash
# apt-cache "Size:" is in bytes; print the total rounded up to whole MB.
total=0
for p in fonts-dejavu fonts-liberation fonts-noto-core fonts-noto-color-emoji; do
  v=$(apt-cache show "$p" 2>/dev/null | awk '/^Size:/ {print $2; exit}')
  case "$v" in ''|*[!0-9]*) continue ;; *) total=$((total + v)) ;; esac
done
printf '%d\n' $(( (total + 1048575) / 1048576 ))
