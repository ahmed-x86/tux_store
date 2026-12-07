#!/bin/bash
v=$(dnf repoquery -q --qf '%{version}' podman 2>/dev/null | sort -V | tail -n1)
printf '%s\n' "${v:-unknown}"
