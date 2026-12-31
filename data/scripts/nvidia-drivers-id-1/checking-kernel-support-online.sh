#!/bin/bash
# checking-kernel-support-online.sh
#
# Used by the silent "check" step `kernel_check` of nvidia-drivers-id-1.json.
#
# Light, online-only look-ahead (nothing is downloaded, nothing is built):
# for the legacy AUR driver branches it compares two dates.
#   1) the date of the last commit to CachyOS/kernel-patches for
#      <kernel x.y>/misc/nvidia-<branch> (CachyOS usually publishes kernel
#      fixes for these drivers before the AUR package picks them up);
#   2) the LastModified date of nvidia-<branch>-dkms in the AUR RPC.
#
# CachyOS newer than the AUR  => the AUR package probably does not contain
#                                the fix for this kernel yet.
# AUR newer than (or equal to) CachyOS => the AUR most likely caught up.
#
# This is a timing hint, not proof: an AUR update can have another reason
# (a new driver version), and a missing CachyOS folder only means nobody has
# published a patch there yet, not that the driver builds.
#
# Contract with the add-on (see SCRIPTS_SYSTEM.md, "check" step):
#   - runs as a normal user, silently, well inside the 20 s default limit;
#   - prints NOTHING and exits 0 when there is nothing to warn about, or when
#     the question cannot be answered (offline, rate limited, unknown
#     package). A check that cannot decide must never block an install;
#   - prints a few plain lines and exits 0 when a warning is due. The JSON
#     captures them in ${kernel_note} and branches on "not empty";
#   - the driver branch comes from $TUX_VAR_DRIVER (or from $1 when run by
#     hand: ./checking-kernel-support-online.sh 580xx).
#   - set TUX_KERNEL_CHECK_DEBUG=1 to see why it stayed silent (stderr).

set -u

dbg() { [ "${TUX_KERNEL_CHECK_DEBUG:-}" = "1" ] && printf 'kernel-check: %s\n' "$*" >&2; return 0; }

B="${TUX_VAR_DRIVER:-${1:-}}"
case "$B" in
  580xx|470xx|390xx|340xx) ;;
  *) dbg "driver '$B' is not a legacy AUR branch, nothing to check"; exit 0 ;;
esac

command -v curl >/dev/null 2>&1 || { dbg "curl is missing"; exit 0; }

KVER="$(uname -r)"
KXY="$(printf '%s\n' "$KVER" | sed -n 's/^\([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
[ -n "$KXY" ] || { dbg "cannot read the kernel version from '$KVER'"; exit 0; }

# --- tiny JSON readers (no jq). Tolerate both minified JSON and the
# pretty-printed JSON GitHub returns ("key": "value", with spaces).
json_str() { # $1=json $2=key -> first string value
  printf '%s\n' "$1" \
    | grep -o "\"$2\"[[:space:]]*:[[:space:]]*\"[^\"]*\"" | head -n1 \
    | sed "s/^\"$2\"[[:space:]]*:[[:space:]]*\"//; s/\"\$//"
}
json_num() { # $1=json $2=key -> first integer value
  printf '%s\n' "$1" \
    | grep -o "\"$2\"[[:space:]]*:[[:space:]]*[0-9][0-9]*" | head -n1 \
    | grep -o '[0-9][0-9]*$'
}

CURL=(curl -gfsS --connect-timeout 5 --max-time 8 -H 'Accept: application/json')

# --- 1) CachyOS: last commit touching this kernel's folder for this branch.
# One request is enough: for a folder that does not exist the API answers [].
COMMITS_API="https://api.github.com/repos/CachyOS/kernel-patches/commits?path=${KXY}/misc/nvidia-${B}&per_page=1"
commit_json="$("${CURL[@]}" "$COMMITS_API" 2>/dev/null)" \
  || { dbg "GitHub request failed (offline or rate limited)"; exit 0; }

case "$(printf '%s' "$commit_json" | tr -d '[:space:]')" in
  '[]'|'') dbg "no CachyOS patches for kernel $KXY with $B (yet)"; exit 0 ;;
esac

# Cut at the first "author" so we read commit.author.date and not the
# committer's date (both are called "date" in the same response).
author_block="${commit_json#*\"author\"}"
cachy_date="$(json_str "$author_block" date)"
[ -n "$cachy_date" ] || { dbg "cannot read the CachyOS commit date"; exit 0; }
cachy_epoch="$(date -d "$cachy_date" +%s 2>/dev/null)"
[ -n "$cachy_epoch" ] || { dbg "cannot convert '$cachy_date' to a timestamp"; exit 0; }

# --- 2) AUR: last update of nvidia-<branch>-dkms.
AUR_API="https://aur.archlinux.org/rpc/v5/info?arg[]=nvidia-${B}-dkms"
aur_json="$("${CURL[@]}" "$AUR_API" 2>/dev/null)" \
  || { dbg "AUR request failed"; exit 0; }
aur_epoch="$(json_num "$aur_json" LastModified)"
[ -n "$aur_epoch" ] || { dbg "AUR has no LastModified for nvidia-${B}-dkms"; exit 0; }

# --- Compare.
if [ "$cachy_epoch" -gt "$aur_epoch" ]; then
  fmt() { date -u -d "@$1" '+%Y-%m-%d %H:%M UTC' 2>/dev/null; }
  echo "Your kernel: $KVER"
  echo "CachyOS kernel patches for nvidia-${B} (Linux ${KXY}): $(fmt "$cachy_epoch")"
  echo "AUR package nvidia-${B}-dkms last updated: $(fmt "$aur_epoch")"
else
  dbg "the AUR package is not older than the CachyOS patches, looks fine"
fi
exit 0
