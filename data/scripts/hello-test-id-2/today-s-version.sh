#!/bin/bash
# The add-on's version is today's date and nothing else (e.g. 2026.12.08).
# Install captures it into the receipt, so the page offers Update when the
# date changes.
date +%Y.%m.%d
