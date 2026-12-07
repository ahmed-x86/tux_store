#!/bin/bash
set -e
[ -z "$TUX_VAR_NEW_PKGS" ] || dnf install -y $TUX_VAR_NEW_PKGS
