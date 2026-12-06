#!/bin/bash
# Prints the installed Craft Anything version, or nothing when it is missing.
name="${TUX_VAR_PKG_NAME:-}"
[ -n "$name" ] || exit 0
rpm -q --qf '%{VERSION}\n' "$name" 2>/dev/null
exit 0
