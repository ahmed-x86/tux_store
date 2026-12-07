#!/bin/bash
file="$(ls /tmp/tux-store-misterdownloadmanager-apt-id-1/*.deb 2>/dev/null | head -n1)"
[ -n "$file" ] || exit 1
dpkg-deb -f "$file" Package 2>/dev/null | head -n1
