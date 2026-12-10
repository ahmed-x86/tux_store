#!/usr/bin/env bash
# Configurable build script for Tux Store (in the spirit of a ./configure).
#
#   ./build.sh                          interactive (asks what to build) on a terminal
#   ./build.sh --yes                    defaults, no questions (CI / scripts)
#   ./build.sh --with-backends=apt,dnf --dist
#   ./build.sh --enable-apt --disable-libalpm --dev
#   ./build.sh --list-backends
#   ./build.sh --dry-run --with-backends=pacman,libalpm
#
# Run `./build.sh --help` for every option.
#
# Fedora build dependencies (same list as the Fedora CI job):
#   sudo dnf install cargo rust pkgconf fontconfig-devel libxkbcommon-devel \
#     libX11-devel libXrandr-devel libXi-devel libXcursor-devel \
#     wayland-devel mesa-libGL-devel curl

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

KNOWN_BACKENDS=(pacman libalpm apt dnf packagekit)
KNOWN_SECONDARY=(flatpak snap)
PORTABLE_SET=(pacman apt dnf)          # every backend that links no C library
ALL_SET=(pacman libalpm apt dnf)       # the Arch build

die()  { echo "build.sh: error: $*" >&2; exit 2; }
warn() { echo "build.sh: warning: $*" >&2; }
note() { echo ">> $*"; }

usage() {
cat <<'USAGE'
Usage: ./build.sh [options]

Backends (which package managers are COMPILED IN; a backend left out is not
built and not linked into the host or any libtux_*.so):
  --with-backends=LIST     exactly this set, comma separated. Names: pacman,
                           libalpm, apt, dnf, or the bundles `all`, `portable`
                           (= pacman,apt,dnf; no C library needed), `none`.
  --enable-BACKEND         add one backend to the default set
  --disable-BACKEND        remove one backend from the default set
  --allow-addons-only      permit an empty backend set (add-on scripts only)
  --with-second-managers=LIST   secondary package managers to compile in
                           (flatpak,snap; default none). They work next to the
                           primary backend and are scaffolds today.
  --enable-flatpak / --enable-snap   add one secondary package manager
  --list-backends          print the known backends and secondary managers and exit
  Default set: `all` where libalpm >= 16 is installed (Arch), otherwise
  `portable`. TUX_PORTABLE=1 forces `portable`.
  libalpm needs pacman and is added automatically. `packagekit` (a scaffold,
  not part of any bundle) needs apt or dnf.

Frontends:
  --enable-gui / --disable-gui   the Slint window (default: on, the only one
                                 that exists today)
  --cli, --tui                   accepted as --enable-cli / --enable-tui, but
                                 refused: there is no CLI or TUI module yet

Build:
  --dev | --profile=dev    fast build, all CPU threads (default)
  --dist | --profile=dist  small, slow build (same as GitHub Actions)
  --jobs=N                 parallel jobs (default: all CPUs for dev, 1 for dist)
  --cargo-args="ARGS"      extra arguments appended to the cargo command
  --no-verify              skip packaging/verify-build.sh after the build
  --dry-run                validate and print the plan, build nothing
  -y, --yes                never ask questions
  -h, --help               this text

Examples:
  ./build.sh --with-backends=apt,dnf --dist     Debian+Fedora-only package
  ./build.sh --with-backends=pacman,libalpm     Arch-only build
  ./build.sh --enable-apt --disable-libalpm     defaults, plus apt, minus libalpm
USAGE
}

detect_cpus() {
  if command -v nproc >/dev/null 2>&1; then nproc --all
  elif [ -f /proc/cpuinfo ]; then grep -c ^processor /proc/cpuinfo
  else echo 4; fi
}
CPU_THREADS=$(detect_cpus)

has_libalpm() {
  local pc=""
  if command -v pkg-config >/dev/null 2>&1; then pc=pkg-config
  elif command -v pkgconf >/dev/null 2>&1; then pc=pkgconf; fi
  [ -n "$pc" ] && "$pc" --exists 'libalpm >= 16.0.0' 2>/dev/null
}

is_known() { local b; for b in "${KNOWN_BACKENDS[@]}"; do [ "$b" = "$1" ] && return 0; done; return 1; }
is_secondary() { local b; for b in "${KNOWN_SECONDARY[@]}"; do [ "$b" = "$1" ] && return 0; done; return 1; }

# ---------- parse options ----------
WITH_LIST=""        # --with-backends given?
SECONDARY_LIST=""
WITH_GIVEN=0
declare -a DELTA=() # ordered enable/disable operations: "+apt" "-libalpm"
ALLOW_EMPTY=0
FRONT_GUI=1; FRONT_CLI=0; FRONT_TUI=0
SECONDARY_DISABLE=""
PROFILE=""; JOBS=""; EXTRA_CARGO=""; VERIFY=1; DRY=0; ASSUME_YES=0; LIST_ONLY=0

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    --list-backends) LIST_ONLY=1 ;;
    --with-backends=*) WITH_GIVEN=1; WITH_LIST="${arg#--with-backends=}" ;;
    --with-second-managers=*) SECONDARY_LIST="${arg#--with-second-managers=}" ;;
    --with-second-package-managers=*) SECONDARY_LIST="${arg#--with-second-package-managers=}" ;;
    --with-overlays=*) SECONDARY_LIST="${arg#--with-overlays=}" ;;   # legacy alias
    --enable-gui) FRONT_GUI=1 ;;
    --disable-gui) FRONT_GUI=0 ;;
    --enable-cli|--cli) FRONT_CLI=1 ;;
    --disable-cli) FRONT_CLI=0 ;;
    --enable-tui|--tui) FRONT_TUI=1 ;;
    --disable-tui) FRONT_TUI=0 ;;
    --enable-flatpak|--enable-snap) SECONDARY_LIST+="${SECONDARY_LIST:+,}${arg#--enable-}" ;;
    --disable-flatpak|--disable-snap) SECONDARY_DISABLE+=" ${arg#--disable-}" ;;
    --enable-*) DELTA+=("+${arg#--enable-}") ;;
    --disable-*) DELTA+=("-${arg#--disable-}") ;;
    --allow-addons-only) ALLOW_EMPTY=1 ;;
    --dev) PROFILE=dev ;;
    --dist) PROFILE=dist ;;
    --profile=*) PROFILE="${arg#--profile=}" ;;
    --jobs=*) JOBS="${arg#--jobs=}" ;;
    --cargo-args=*) EXTRA_CARGO="${arg#--cargo-args=}" ;;
    --no-verify) VERIFY=0 ;;
    --dry-run|--print-config) DRY=1 ;;
    -y|--yes|--non-interactive) ASSUME_YES=1 ;;
    *) die "unknown option '$arg' (see --help)" ;;
  esac
done

if [ "$LIST_ONLY" = 1 ]; then
  cat <<'LIST'
Backends:
  pacman   Arch/pacman via the pacman CLI (Direct engine)         no C library
  libalpm  Arch in-process libalpm engine (implies pacman)        needs libalpm >= 16
  apt      Debian/Ubuntu apt/dpkg                                 no C library
  dnf      Fedora/RHEL dnf (DNF4 and DNF5)                        no C library
  packagekit  PackageKit engine for deb/rpm (SCAFFOLD, not selectable yet; needs apt or dnf)
Secondary package managers (work next to the primary backend; scaffolds): flatpak, snap
Bundles: all = pacman,libalpm,apt,dnf   portable = pacman,apt,dnf   none = (add-ons only)
Frontends: gui (Slint window, available) · cli, tui (not implemented yet)
LIST
  exit 0
fi

# ---------- resolve the backend set ----------
declare -A SEL=()
expand_into_sel() {   # NAME-or-bundle -> SEL
  local item="$1" b
  case "$item" in
    all) for b in "${ALL_SET[@]}"; do SEL[$b]=1; done ;;
    portable) for b in "${PORTABLE_SET[@]}"; do SEL[$b]=1; done ;;
    none|"") ;;
    *) is_known "$item" || die "unknown backend '$item' (known: ${KNOWN_BACKENDS[*]}, or all/portable/none)"
       SEL[$item]=1 ;;
  esac
}

default_set_name() {
  if [ "${TUX_PORTABLE:-0}" = "1" ]; then echo portable
  elif has_libalpm; then echo all
  else echo portable; fi
}

interactive=0
if [ -t 0 ] && [ "$ASSUME_YES" = 0 ] && [ "$WITH_GIVEN" = 0 ] && [ "${#DELTA[@]}" = 0 ] \
   && [ -z "$PROFILE" ] && [ "$DRY" = 0 ]; then
  interactive=1
fi

IS_FEDORA=0
if [ -r /etc/os-release ] && grep -qi '^ID=.*fedora' /etc/os-release; then IS_FEDORA=1; fi

if [ "$interactive" = 1 ]; then
  echo "=================================================="
  echo "   tux build script   (./build.sh --help for flags)"
  echo "=================================================="
  if [ "$IS_FEDORA" = 1 ]; then
    echo
    echo "تنبيه (Fedora) — قبل البناء تأكد من تثبيت تبعيات البناء التالية:"
    echo '  sudo dnf install cargo rust pkgconf fontconfig-devel libxkbcommon-devel \'
    echo '    libX11-devel libXrandr-devel libXi-devel libXcursor-devel \'
    echo '    wayland-devel mesa-libGL-devel curl'
    echo "(مجرد تنبيه — لن يُثبَّت أي شيء تلقائيًا)"
  fi
  echo "Detected ${CPU_THREADS} core(s)/thread(s) on this machine."
  echo
  echo "Which package-manager backends should be compiled in?"
  echo "  1) all        pacman + libalpm + apt + dnf   (Arch; needs libalpm >= 16)"
  echo "  2) portable   pacman + apt + dnf             (Fedora/Ubuntu/anything; no libalpm)"
  echo "  3) custom     type your own list"
  def=1; [ "$(default_set_name)" = portable ] && def=2
  read -rp "Your choice [1/2/3] (Enter = $def): " c; c="${c:-$def}"
  case "$c" in
    1) WITH_GIVEN=1; WITH_LIST=all ;;
    2) WITH_GIVEN=1; WITH_LIST=portable ;;
    3) read -rp "Backends (comma separated, e.g. apt,dnf): " WITH_LIST; WITH_GIVEN=1 ;;
    *) die "invalid choice" ;;
  esac
  echo
  echo "Build mode:"
  echo "  1) Fast build for local development/testing (default)"
  echo "  2) Strong, very slow build -> smallest binary (same as GitHub Actions)"
  read -rp "Your choice [1/2] (Enter = 1): " m; m="${m:-1}"
  case "$m" in 1) PROFILE=dev ;; 2) PROFILE=dist ;; *) die "invalid choice" ;; esac
fi

if [ "$WITH_GIVEN" = 1 ]; then
  [ "${#DELTA[@]}" = 0 ] || die "--with-backends cannot be combined with --enable-X/--disable-X"
  IFS=',' read -r -a items <<<"$WITH_LIST"
  for it in "${items[@]}"; do expand_into_sel "$it"; done
else
  expand_into_sel "$(default_set_name)"
  for d in "${DELTA[@]}"; do
    name="${d:1}"
    is_known "$name" || die "unknown backend '$name' in ${d:0:1}${name} (known: ${KNOWN_BACKENDS[*]})"
    if [ "${d:0:1}" = "+" ]; then SEL[$name]=1; else unset "SEL[$name]"; fi
  done
fi

# secondary package managers
declare -A OSEL=()
if [ -n "$SECONDARY_LIST" ]; then
  IFS=',' read -r -a oitems <<<"$SECONDARY_LIST"
  for o in "${oitems[@]}"; do
    [ -z "$o" ] && continue
    is_secondary "$o" || die "unknown secondary package manager '$o' (known: ${KNOWN_SECONDARY[*]})"
    OSEL[$o]=1
  done
fi
for o in $SECONDARY_DISABLE; do unset "OSEL[$o]"; done

NOTES=()
if [ -n "${SEL[libalpm]:-}" ] && [ -z "${SEL[pacman]:-}" ]; then
  SEL[pacman]=1; NOTES+=("libalpm needs pacman: pacman was added to the set")
fi

# ---------- validate ----------
ERRORS=()
if [ "${#SEL[@]}" = 0 ] && [ "$ALLOW_EMPTY" = 0 ]; then
  ERRORS+=("the backend set is empty: the build would contain no package manager at all. Pick at least one (see --list-backends) or pass --allow-addons-only for an add-ons-only build")
fi
if [ -n "${SEL[libalpm]:-}" ] && ! has_libalpm; then
  msg="libalpm is selected but 'pkg-config libalpm >= 16' was not found (install the libalpm development files, or drop libalpm: --disable-libalpm)"
  if [ "$DRY" = 1 ]; then NOTES+=("WARNING: $msg"); else ERRORS+=("$msg"); fi
fi
if [ -n "${SEL[packagekit]:-}" ] && [ -z "${SEL[apt]:-}" ] && [ -z "${SEL[dnf]:-}" ]; then
  ERRORS+=("packagekit is an alternative engine for the deb/rpm families and needs apt or dnf in the set")
fi
if [ "$FRONT_CLI" = 1 ]; then ERRORS+=("--cli: there is no CLI frontend module in this tree yet (see DOCS/BUILD_CONFIGURATION.md)"); fi
if [ "$FRONT_TUI" = 1 ]; then ERRORS+=("--tui: there is no TUI frontend module in this tree yet (see DOCS/BUILD_CONFIGURATION.md)"); fi
if [ "$FRONT_GUI" = 0 ] && [ "$FRONT_CLI" = 0 ] && [ "$FRONT_TUI" = 0 ]; then
  ERRORS+=("no frontend selected: the host needs a module that runs the main loop (--enable-gui)")
fi
if [ "${#ERRORS[@]}" -gt 0 ]; then
  for e in "${ERRORS[@]}"; do echo "build.sh: error: $e" >&2; done
  exit 2
fi

PROFILE="${PROFILE:-dev}"
case "$PROFILE" in dev|dist) ;; *) die "unknown profile '$PROFILE' (dev or dist)" ;; esac
if [ -z "$JOBS" ]; then
  if [ "$PROFILE" = dist ]; then JOBS=1; else JOBS="$CPU_THREADS"; fi
fi
case "$JOBS" in ''|*[!0-9]*) die "--jobs needs a number" ;; esac

# ---------- translate to cargo ----------
FEATS=()
for b in "${KNOWN_BACKENDS[@]}"; do
  [ -n "${SEL[$b]:-}" ] && FEATS+=("tux-prime-package-manager/$b")
done
for o in "${KNOWN_SECONDARY[@]}"; do
  [ -n "${OSEL[$o]:-}" ] && FEATS+=("tux-prime-package-manager/second-$o")
done
[ "${#SEL[@]}" = 0 ] && FEATS+=("tux-prime-package-manager/addons-only")
FEATURE_CSV=$(IFS=,; echo "${FEATS[*]}")

CARGO=(cargo build --profile "$PROFILE" --workspace --no-default-features --features "$FEATURE_CSV" --jobs "$JOBS")
[ "$FRONT_GUI" = 0 ] && CARGO+=(--exclude tux-ui)
# The backend crates are workspace members, so `--workspace` would still compile
# the ones that are switched off (they just would not be linked). Exclude them
# so an excluded backend is genuinely never built.
[ -z "${SEL[pacman]:-}" ] && CARGO+=(--exclude tux-pacman --exclude tux-libalpm)
[ -z "${SEL[apt]:-}" ] && CARGO+=(--exclude tux-apt)
[ -z "${SEL[dnf]:-}" ] && CARGO+=(--exclude tux-dnf)
[ -z "${SEL[packagekit]:-}" ] && CARGO+=(--exclude tux-packagekit)
[ "${#OSEL[@]}" = 0 ] && CARGO+=(--exclude tux-second-package-manager)
# shellcheck disable=SC2206
[ -n "$EXTRA_CARGO" ] && CARGO+=($EXTRA_CARGO)

OUT_SUB=debug; [ "$PROFILE" = dist ] && OUT_SUB=dist
OUT_DIR="${CARGO_TARGET_DIR:-target}/$OUT_SUB"

EXPECT_CSV=""
for b in "${KNOWN_BACKENDS[@]}"; do [ -n "${SEL[$b]:-}" ] && EXPECT_CSV+="${EXPECT_CSV:+,}$b"; done
for o in "${KNOWN_SECONDARY[@]}"; do [ -n "${OSEL[$o]:-}" ] && EXPECT_CSV+="${EXPECT_CSV:+,}$o"; done
EXPECT_CSV="${EXPECT_CSV:-none}"

# ---------- summary ----------
echo "=================================================="
echo " Tux Store build configuration"
echo "=================================================="
printf ' %-10s' "backends:"
for b in "${KNOWN_BACKENDS[@]}"; do
  if [ -n "${SEL[$b]:-}" ]; then printf '[x] %-8s' "$b"; else printf '[ ] %-8s' "$b"; fi
done
echo
printf ' %-11s' "secondary:"
for o in "${KNOWN_SECONDARY[@]}"; do
  if [ -n "${OSEL[$o]:-}" ]; then printf '[x] %-8s' "$o"; else printf '[ ] %-8s' "$o"; fi
done
echo
printf ' %-10s%s\n' "frontends:" "gui=$([ $FRONT_GUI = 1 ] && echo yes || echo no)  cli=no  tui=no"
printf ' %-10s%s (jobs: %s)\n' "profile:" "$PROFILE" "$JOBS"
printf ' %-10s%s\n' "output:" "$OUT_DIR"
for n in "${NOTES[@]:-}"; do [ -n "$n" ] && echo " note: $n"; done
echo " cargo:     ${CARGO[*]}"
echo "--------------------------------------------------"
if [ "$DRY" = 1 ]; then echo "(dry run: nothing was built)"; exit 0; fi

if [ "$PROFILE" = dev ]; then
  export RUSTFLAGS="${RUSTFLAGS:-} -C codegen-units=${JOBS}"
fi
"${CARGO[@]}"

echo
note "Build finished. Output is in: $OUT_DIR/"

if [ "$VERIFY" = 1 ]; then
  if [ -x packaging/verify-build.sh ]; then
    echo
    note "Verifying that the build contains exactly: $EXPECT_CSV"
    packaging/verify-build.sh --expect="$EXPECT_CSV" "$OUT_DIR"
  else
    warn "packaging/verify-build.sh not found; skipping verification"
  fi
fi
