#!/bin/bash
set -e
[ -z "$TUX_VAR_NEW_PKGS" ] || dnf install -y $TUX_VAR_NEW_PKGS
command -v fc-cache >/dev/null 2>&1 && fc-cache -f >/dev/null 2>&1 || true
