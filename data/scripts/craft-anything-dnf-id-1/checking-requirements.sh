#!/bin/bash
# Prints a message when something is missing; an empty line means "ready".
[ "$(id -u)" -ne 0 ] || { echo "Tux Store is running as root. Start it as a normal user; it asks for the password only when needed."; exit 0; }
for t in pkexec dnf rpm curl; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
case "$(uname -m)" in
  x86_64|amd64|aarch64|arm64|riscv64) ;;
  *) echo "Craft Anything has no official package for this architecture ($(uname -m))."; exit 0 ;;
esac
# dnf4 and dnf5 do not share one stable lock-file path, so look for a
# running dnf instead; if none is found, dnf itself reports any lock.
if command -v pgrep >/dev/null 2>&1 && { pgrep -x dnf >/dev/null 2>&1 || pgrep -x dnf5 >/dev/null 2>&1; }; then
  echo "dnf is already running. Another package manager may be running. Wait for it to finish, then try again."
  exit 0
fi
echo ""
