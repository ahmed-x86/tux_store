#!/bin/bash
v=$(apt-cache show podman 2>/dev/null | awk '/^Version:/ {print $2; exit}')
printf '%s\n' "${v:-unknown}"
