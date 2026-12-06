#!/bin/bash
out=""
for p in $TUX_VAR_PKGS; do
  apt-cache show "$p" >/dev/null 2>&1 || continue      # not in your repositories: handled below
  dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed" || out="$out $p"
done
printf '%s\n' $out
