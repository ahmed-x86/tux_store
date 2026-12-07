#!/bin/bash
out=""
for p in $TUX_VAR_PKGS; do
  [ -n "$(dnf repoquery -q --qf '%{name}' "$p" 2>/dev/null)" ] || out="$out $p"
done
printf '%s\n' $out
