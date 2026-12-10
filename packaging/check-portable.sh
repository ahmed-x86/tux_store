#!/usr/bin/env bash
# Verify a portable build (`--no-default-features --features tux-prime-package-manager/portable`)
# is safe to ship to arbitrary distros, and that it contains exactly the backends it should.
# Usage: ./packaging/check-portable.sh [bin-dir]
# The default is the "dist" profile inside the portable target directory.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_DIR="${1:-${CARGO_TARGET_DIR:-target/ubuntu}/dist}"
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
    # sort -V puts the smaller version first: if that is not `highest`, then
    # `highest` is newer than the allowed baseline.
    if [[ "$(printf '%s\n%s\n' "$MAX_GLIBC" "$highest" | sort -V | head -1)" != "$highest" ]]; then
      echo "::error::$(basename "$f") needs GLIBC_$highest (> $MAX_GLIBC)"; fail=1
    fi
  fi
  # 3. Every shared dependency resolves in this container.
  if ldd "$f" | grep -q 'not found'; then
    ldd "$f" | grep 'not found'
    echo "::error::$(basename "$f") has unresolved shared libraries"; fail=1
  fi
}

for f in "$BIN_DIR/tux-store" "$BIN_DIR"/libtux_*.so; do
  [[ -f "$f" ]] || { echo "::error::missing $f"; fail=1; continue; }
  check_file "$f"
done

# 4. Exactly the portable backend set is compiled in (no libalpm). Override with
#    EXPECT_BACKENDS=apt,dnf when checking a trimmed build.
"$ROOT/packaging/verify-build.sh" --expect="${EXPECT_BACKENDS:-pacman,apt,dnf}" "$BIN_DIR" || fail=1

exit "$fail"
