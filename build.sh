#!/usr/bin/env bash
# Build script for the tux project.
# Lets you choose between:
#   1) Strong/slow build (same mode used in GitHub Actions) -> smallest binary
#   2) Fast build for local development/testing -> uses all CPU cores/threads
#
# Fedora build dependencies (same list as the Fedora CI job):
#   sudo dnf install cargo rust pkgconf fontconfig-devel libxkbcommon-devel \
#     libX11-devel libXrandr-devel libXi-devel libXcursor-devel \
#     wayland-devel mesa-libGL-devel curl

set -euo pipefail

# ---------- detect number of CPU cores/threads ----------
detect_cpus() {
    if command -v nproc >/dev/null 2>&1; then
        nproc --all
    elif [ -f /proc/cpuinfo ]; then
        grep -c ^processor /proc/cpuinfo
    else
        echo 4   # fallback value if detection fails
    fi
}

CPU_THREADS=$(detect_cpus)

# libalpm only exists on Arch-based systems. GitHub Actions mirrors this split:
#   * Arch job    -> Arch container, default features (libalpm engine on)
#   * Fedora job  -> packaging/build-rpm.sh, --no-default-features (no libalpm)
#   * Ubuntu job  -> packaging/build-portable.sh, --no-default-features
# A plain `cargo build --release` on Fedora compiles alpm-sys, whose build
# script dies with "Package 'libalpm' not found". So the script asks first
# (below) whether to build normally with the Arch libalpm engine or without
# it; the detection here only picks the default answer to that question
# (pressing Enter): normal where libalpm exists, portable where it does not.
HAS_LIBALPM=0
_pc=""
if command -v pkg-config >/dev/null 2>&1; then
    _pc=pkg-config
elif command -v pkgconf >/dev/null 2>&1; then
    _pc=pkgconf
fi
if [ -n "$_pc" ] && "$_pc" --exists 'libalpm >= 16.0.0' 2>/dev/null; then
    HAS_LIBALPM=1
fi
unset _pc

# Fedora? (only used to show the build-dependencies warning below)
IS_FEDORA=0
if [ -r /etc/os-release ] && grep -qi '^ID=.*fedora' /etc/os-release; then
    IS_FEDORA=1
fi
if [ "$IS_FEDORA" != "1" ] && [ "$HAS_LIBALPM" != "1" ] \
    && command -v dnf >/dev/null 2>&1 && ! command -v pacman >/dev/null 2>&1; then
    IS_FEDORA=1
fi

DEFAULT_FEATURE_CHOICE=1
[ "$HAS_LIBALPM" = "1" ] || DEFAULT_FEATURE_CHOICE=2
[ "${TUX_PORTABLE:-0}" = "1" ] && DEFAULT_FEATURE_CHOICE=2

echo "=================================================="
echo "   tux build script"
echo "=================================================="

if [ "$IS_FEDORA" = "1" ]; then
    echo
    echo "تنبيه (Fedora) — قبل البناء تأكد من تثبيت تبعيات البناء التالية:"
    echo '  sudo dnf install cargo rust pkgconf fontconfig-devel libxkbcommon-devel \'
    echo '    libX11-devel libXrandr-devel libXi-devel libXcursor-devel \'
    echo '    wayland-devel mesa-libGL-devel curl'
    echo "(مجرد تنبيه — لن يُثبَّت أي شيء تلقائيًا)"
fi

echo "Detected ${CPU_THREADS} core(s)/thread(s) on this machine."
echo
echo "Choose how to build:"
echo "  1) Normal build (with Arch libalpm engine)"
echo "  2) Without libalpm (portable) (للذين لا يستخدمون توزيعات مبنية على Arch Linux)"
echo
if [ "${TUX_PORTABLE:-0}" = "1" ]; then
    feature_choice=2
    echo ">> TUX_PORTABLE=1: building without libalpm"
else
    read -rp "Your choice [1/2] (press Enter = ${DEFAULT_FEATURE_CHOICE}): " feature_choice
    feature_choice="${feature_choice:-$DEFAULT_FEATURE_CHOICE}"
fi

FEATURE_ARGS=()
case "$feature_choice" in
    1) FEATURE_ARGS=() ;;
    2) FEATURE_ARGS=(--no-default-features) ;;
    *)
        echo "Invalid choice. Please choose 1 or 2."
        exit 1
        ;;
esac
FEATURE_LABEL="${FEATURE_ARGS[*]:-default features (libalpm engine)}"

echo
echo "Choose a build mode:"
echo "  1) Strong, very slow build  -> smallest binary (same as GitHub Actions)"
echo "  2) Fast build for local development/testing (default)"
echo
read -rp "Your choice [1/2] (press Enter = 2): " choice
choice="${choice:-2}"

case "$choice" in
    1)
        echo
        echo ">> Building in strong/slow mode (profile = dist) ..."
        echo ">> Warning: this can take a very long time, same as GitHub Actions."
        echo

        echo ">> Features: ${FEATURE_LABEL}"
        echo

        # Slow, mostly sequential build, for the smallest possible binary
        CARGO_BUILD_JOBS="1" \
            cargo build --profile dist --workspace "${FEATURE_ARGS[@]}"

        echo
        echo ">> Strong build finished. Output is in: target/dist/"
        ;;
    2)
        echo
        echo ">> Building in fast mode (profile = dev) using ${CPU_THREADS} thread(s) ..."
        echo

        # Use all available cores/threads to speed up compilation
        export CARGO_BUILD_JOBS="${CPU_THREADS}"
        export RUSTFLAGS="${RUSTFLAGS:-} -C codegen-units=${CPU_THREADS}"

        echo ">> Features: ${FEATURE_LABEL}"
        echo

        cargo build --profile dev --workspace --jobs "${CPU_THREADS}" "${FEATURE_ARGS[@]}"

        echo
        echo ">> Fast build finished. Output is in: target/debug/"
        ;;
    *)
        echo "Invalid choice. Please choose 1 or 2."
        exit 1
        ;;
esac