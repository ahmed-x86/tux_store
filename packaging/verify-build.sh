#!/usr/bin/env bash
# Prove that a build contains exactly the package backends it was configured
# with, and nothing else.
#
# Every backend crate compiles one unique marker string into every binary that
# links it (`tux-backend-marker:<key>`). The pure-Rust backends add no NEEDED
# entry and release builds are stripped, so neither `readelf` nor `nm` can
# tell whether apt/dnf/pacman code is inside a binary; the marker can.
#
# Usage:
#   packaging/verify-build.sh --expect=pacman,apt,dnf[,libalpm,packagekit,flatpak,snap] [BIN_DIR]
#
# Rules (the marker is looked for in the host and in every libtux_*.so):
#   * a backend that is expected must appear in at least one artifact
#     (modules that only *detect* the manager do not necessarily contain
#     every engine, so "at least one" is the honest check);
#   * a backend that is NOT expected must appear in none;
#   * `libalpm` also must not appear as a NEEDED entry unless it is expected.
#
# BIN_DIR defaults to $CARGO_TARGET_DIR/dist or target/dist. Exit status 0 = ok.
set -euo pipefail

ALL_BACKENDS=(pacman libalpm apt dnf packagekit flatpak snap)
EXPECT=""
BIN_DIR=""

usage() {
  sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'
  exit "${1:-0}"
}

for arg in "$@"; do
  case "$arg" in
    --expect=*) EXPECT="${arg#--expect=}" ;;
    -h|--help) usage 0 ;;
    -*) echo "verify-build: unknown option $arg" >&2; usage 2 ;;
    *) BIN_DIR="$arg" ;;
  esac
done
[[ -n "$EXPECT" ]] || { echo "verify-build: --expect=LIST is required (use --expect=none for add-ons only)" >&2; exit 2; }
BIN_DIR="${BIN_DIR:-${CARGO_TARGET_DIR:-target}/dist}"

declare -A expected=()
if [[ "$EXPECT" != "none" ]]; then
  IFS=',' read -r -a want <<<"$EXPECT"
  for b in "${want[@]}"; do
    case " ${ALL_BACKENDS[*]} " in
      *" $b "*) expected[$b]=1 ;;
      *) echo "verify-build: unknown backend '$b' (known: ${ALL_BACKENDS[*]})" >&2; exit 2 ;;
    esac
  done
fi

artifacts=()
[[ -f "$BIN_DIR/tux-store" ]] && artifacts+=("$BIN_DIR/tux-store")
for f in "$BIN_DIR"/libtux_*.so; do [[ -f "$f" ]] && artifacts+=("$f"); done
if [[ ${#artifacts[@]} -eq 0 ]]; then
  echo "::error::verify-build: no tux-store / libtux_*.so in $BIN_DIR" >&2
  exit 1
fi

fail=0
declare -A seen=()
printf '%-26s' "artifact"; printf '%-11s' "${ALL_BACKENDS[@]}"; echo
for f in "${artifacts[@]}"; do
  printf '%-26s' "$(basename "$f")"
  for b in "${ALL_BACKENDS[@]}"; do
    if grep -aqF "tux-backend-marker:$b" "$f"; then
      seen[$b]=1
      printf '%-11s' "yes"
      if [[ -z "${expected[$b]:-}" ]]; then
        echo; echo "::error::$(basename "$f") contains the excluded backend '$b'"; fail=1
      fi
    else
      printf '%-11s' "-"
    fi
  done
  echo
  if [[ -z "${expected[libalpm]:-}" ]] && command -v readelf >/dev/null 2>&1 \
     && readelf -d "$f" 2>/dev/null | grep -qi 'NEEDED.*libalpm'; then
    echo "::error::$(basename "$f") links libalpm but libalpm is not expected"; fail=1
  fi
done

for b in "${!expected[@]}"; do
  if [[ -z "${seen[$b]:-}" ]]; then
    echo "::error::expected backend '$b' is not in any artifact"; fail=1
  fi
done

if [[ $fail -eq 0 ]]; then
  echo "verify-build: OK — backends in this build: ${EXPECT}"
fi
exit "$fail"
