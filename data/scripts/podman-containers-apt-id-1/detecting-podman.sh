#!/bin/bash
status="$(dpkg-query -W -f='${Status}' podman 2>/dev/null || true)"
[ "$status" = "install ok installed" ] || exit 0
dpkg-query -W -f='${Version}' podman 2>/dev/null | head -n1
exit 0
