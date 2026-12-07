#!/bin/bash
set -e
export DEBIAN_FRONTEND=noninteractive
[ -z "$TUX_VAR_NEW_PKGS" ] || { apt-get update; apt-get install -y $TUX_VAR_NEW_PKGS; }
command -v fc-cache >/dev/null 2>&1 && fc-cache -f >/dev/null 2>&1 || true
