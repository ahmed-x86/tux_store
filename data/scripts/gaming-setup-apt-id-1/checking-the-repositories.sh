#!/bin/bash
out=""
for p in $TUX_VAR_PKGS; do
  apt-cache show "$p" >/dev/null 2>&1 || out="$out $p"
done
printf '%s\n' $out
