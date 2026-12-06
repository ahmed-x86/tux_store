#!/bin/bash
# Prints the installed Craft Anything version, or nothing when it is missing.
name="${TUX_VAR_PKG_NAME:-}"
[ -n "$name" ] || exit 0
status="$(dpkg-query -W -f='${Status}' "$name" 2>/dev/null || true)"
if [ "$status" = "install ok installed" ]; then
    version="$(dpkg-query -W -f='${Version}' "$name" 2>/dev/null || true)"
    printf '%s\n' "${version%-*}"
fi
exit 0
