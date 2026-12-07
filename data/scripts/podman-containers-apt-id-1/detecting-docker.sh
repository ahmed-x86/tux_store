#!/bin/bash
for p in docker.io docker-ce docker-ce-cli docker-cli; do
  dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed" && { echo yes; exit 0; }
done
echo no
