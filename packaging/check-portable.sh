#!/usr/bin/env bash
# Verify a --no-default-features build is safe to ship to arbitrary distros.
# Usage: ./packaging/check-portable.sh [target-dir]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="${1:-${CARGO_TARGET_DIR:-target/ubuntu}}"
MAX_GLIBC="${MAX_GLIBC:-2.35}"
fail=0

check_file() {
  local f="$1"
  echo "== $f"
  # 1. No hard link to libalpm: every binary must dlopen-free.
  if readelf -d "$f" | grep -qi 'NEEDED.*libalpm'; then
    echo "::error::$(basename "$f") still links libalpm"; fail=1
  fi
  # 2. Only glibc symbols available on the baseline (22.04 = 2.35).
  local highest
  highest="$(objdump -T "$f" 2>/dev/null | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1 || true)"
  if [[ -n "$highest" ]]; then
    echo "   highest GLIBC requirement: $highest"
    if [[ "$(printf '%s\n%s\n' "$MAX_GLIBC" "$highest" | sort -V | head -1)" != "$MAX_GLIBC" ]]; then
      echo "::error::$(basename "$f") needs GLIBC_$highest (> $MAX_GLIBC)"; fail=1
    fi
  fi
  # 3. Every shared dependency resolves in this container.
  if ldd "$f" | grep -q 'not found'; then
    ldd "$f" | grep 'not found'
    echo "::error::$(basename "$f") has unresolved shared libraries"; fail=1
  fi
}

for f in "$TARGET_DIR/tux-store" "$TARGET_DIR"/libtux_*.so; do
  [[ -f "$f" ]] || { echo "::error::missing $f"; fail=1; continue; }
  check_file "$f"
done

exit "$fail"
