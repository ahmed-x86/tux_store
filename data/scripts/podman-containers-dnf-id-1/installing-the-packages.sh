#!/bin/bash
set -e
[ -n "$TUX_VAR_NEW_PKGS" ] || { echo "Nothing to install."; exit 0; }
# shellcheck disable=SC2086
dnf install -y $TUX_VAR_NEW_PKGS
