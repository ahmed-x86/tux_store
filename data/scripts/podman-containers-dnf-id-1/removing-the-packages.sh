#!/bin/bash
inst=""
for p in $TUX_VAR_RECORDED_PACKAGES; do
  rpm -q "$p" >/dev/null 2>&1 && inst="$inst $p"
done
if [ -z "$inst" ]; then echo "None of the recorded packages are installed any more."; exit 0; fi
echo "Removing:$inst"
# shellcheck disable=SC2086
for pass in 1 2; do
  for p in $inst; do
    rpm -q "$p" >/dev/null 2>&1 || continue
    if dnf remove -y "$p" >/dev/null 2>&1; then echo "removed $p"; elif [ "$pass" = 2 ]; then echo "kept $p (other software needs it)"; fi
  done
done
exit 0
