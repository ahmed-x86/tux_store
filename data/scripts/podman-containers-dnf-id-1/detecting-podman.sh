#!/bin/bash
rpm -q --qf '%{VERSION}\n' podman 2>/dev/null
exit 0
