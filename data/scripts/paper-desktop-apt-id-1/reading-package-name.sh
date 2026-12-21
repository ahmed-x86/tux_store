#!/bin/bash
file="$(ls $HOME/.cache/tux-store-paper-desktop-apt-id-1/*.deb 2>/dev/null | head -n1)"
[ -n "$file" ] || exit 1
dpkg-deb -f "$file" Package 2>/dev/null | head -n1
