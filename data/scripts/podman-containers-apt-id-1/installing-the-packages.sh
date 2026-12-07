#!/bin/bash
set -e
[ -n "$TUX_VAR_NEW_PKGS" ] || { echo "Nothing to install."; exit 0; }
export DEBIAN_FRONTEND=noninteractive
apt-get update
# shellcheck disable=SC2086
apt-get install -y $TUX_VAR_NEW_PKGS
