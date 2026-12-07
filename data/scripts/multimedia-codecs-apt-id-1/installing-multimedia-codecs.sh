#!/bin/bash
set -e
export DEBIAN_FRONTEND=noninteractive
[ -z "$TUX_VAR_NEW_PKGS" ] || { apt-get update; apt-get install -y $TUX_VAR_NEW_PKGS; }
