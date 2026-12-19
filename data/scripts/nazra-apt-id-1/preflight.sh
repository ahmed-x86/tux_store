#!/bin/bash
# Prints "" when everything needed is present, or one sentence per problem.
# Always exits 0: the JSON branches on the captured text.
set -u

err=""
if [ "$(uname -m)" != "x86_64" ]; then
  err="This add-on installs an amd64 Debian package, but this machine is $(uname -m)."
fi
for t in curl dpkg apt-get pkexec; do
  if ! command -v "$t" >/dev/null 2>&1; then
    err="${err:+$err }Missing command: $t."
  fi
done
if [ -z "$err" ] && ! curl -fsSI --max-time 15 https://github.com >/dev/null 2>&1; then
  err="Could not reach GitHub. Check your internet connection."
fi
printf '%s' "$err"
