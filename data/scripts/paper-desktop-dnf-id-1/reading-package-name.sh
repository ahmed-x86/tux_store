#!/bin/bash
file="$(ls $HOME/.cache/tux-store-paper-desktop-dnf-id-1/*.rpm 2>/dev/null | head -n1)"
[ -n "$file" ] || exit 1
rpm -qp --qf '%{NAME}\n' "$file" 2>/dev/null | head -n1
