#!/bin/bash
[ "$(id -u)" -ne 0 ] || { echo "Tux Store is running as root. Start it as a normal user; it asks for the password only when needed."; exit 0; }
for t in pkexec curl dnf rpm systemctl; do
  command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done
if command -v pgrep >/dev/null 2>&1 && { pgrep -x dnf >/dev/null 2>&1 || pgrep -x dnf5 >/dev/null 2>&1; }; then
  echo "dnf is already running. Another package manager may be running. Wait for it to finish, then try again."
  exit 0
fi
echo ""

avail=$(df -Pk / | awk 'NR==2 {print $4}')
[ "${avail:-0}" -ge 2097152 ] || { echo "Less than 2 GiB of free space on /. Container images need room: free some space first."; exit 0; }
curl -fsI --max-time 10 https://fedoraproject.org >/dev/null 2>&1 || { echo "No internet connection (fedoraproject.org is unreachable)."; exit 0; }
