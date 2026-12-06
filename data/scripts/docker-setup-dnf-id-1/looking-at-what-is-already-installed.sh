#!/bin/bash
out=""
for p in $TUX_VAR_PKGS; do
  [ -n "$(dnf repoquery -q --qf '%{name}' "$p" 2>/dev/null)" ] || continue      # not in your repositories: handled below
  rpm -q "$p" >/dev/null 2>&1 || out="$out $p"
done
printf '%s\n' $out
