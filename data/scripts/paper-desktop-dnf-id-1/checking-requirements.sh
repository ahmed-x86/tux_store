#!/bin/bash
for t in curl pkexec dnf rpm; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
if command -v pgrep >/dev/null 2>&1 && { pgrep -x dnf >/dev/null 2>&1 || pgrep -x dnf5 >/dev/null 2>&1; }; then
  echo "dnf is already running. Another package manager may be running. Wait for it to finish, then try again."
  exit 0
fi
echo ""
