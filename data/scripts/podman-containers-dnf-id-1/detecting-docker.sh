#!/bin/bash
for p in moby-engine docker-ce docker-ce-cli docker-cli; do
  rpm -q "$p" >/dev/null 2>&1 && { echo yes; exit 0; }
done
echo no
