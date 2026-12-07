#!/bin/bash
# %{downloadsize} is in bytes; print the total rounded up to whole MB.
total=0
for p in dejavu-sans-fonts liberation-sans-fonts google-noto-sans-fonts google-noto-color-emoji-fonts; do
  v=$(dnf repoquery -q --qf '%{downloadsize}' "$p" 2>/dev/null | awk 'NR==1 {print; exit}')
  case "$v" in ''|*[!0-9]*) continue ;; *) total=$((total + v)) ;; esac
done
printf '%d\n' $(( (total + 1048575) / 1048576 ))
