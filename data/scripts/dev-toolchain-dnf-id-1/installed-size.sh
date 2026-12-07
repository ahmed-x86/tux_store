#!/bin/bash
# %{installsize} is in bytes; print the total rounded up to whole MB.
total=0
for p in gcc gcc-c++ make git; do
  v=$(dnf repoquery -q --qf '%{installsize}' "$p" 2>/dev/null | awk 'NR==1 {print; exit}')
  case "$v" in ''|*[!0-9]*) continue ;; *) total=$((total + v)) ;; esac
done
printf '%d\n' $(( (total + 1048575) / 1048576 ))
