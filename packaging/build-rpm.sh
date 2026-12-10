#!/usr/bin/env bash
# Build the Fedora/RHEL-family .rpm INSIDE a fedora container.
#
# Usage (inside the container, from the repository root):
#   VERSION=0.20.0 OUT=/work/dist ./packaging/build-rpm.sh
#
# Same build flags as the portable artifacts: --profile dist with
# the `portable` backend bundle (no libalpm engine), so the RPM runs on Fedora and
# the RHEL family with the dnf adapter built in.
#
# The compile and the file staging happen here, where the working directory
# is known. rpmbuild only packages the staged payload, so the build does not
# depend on rpm 4 vs rpm 6 build-directory layout.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)}"
OUT="${OUT:-dist}"
SPEC="packaging/tux-store.spec"

echo "== building Fedora RPM for Tux Store $VERSION"
echo "== glibc: $(ldd --version | head -1)"

# ── 1. compile ───────────────────────────────────────────────────────────────
TARGET_DIR="${CARGO_TARGET_DIR:-target/fedora}"
case "$TARGET_DIR" in
  /*) ;;
  *)  TARGET_DIR="$ROOT/$TARGET_DIR" ;;
esac

CARGO_TARGET_DIR="$TARGET_DIR" \
  cargo build --profile dist --workspace --no-default-features --features tux-prime-package-manager/portable

BIN_DIR="$TARGET_DIR/dist"
[[ -x "$BIN_DIR/tux-store" ]] || { echo "missing $BIN_DIR/tux-store" >&2; exit 1; }

# ── 2. stage the payload ─────────────────────────────────────────────────────
TOPDIR="$(mktemp -d)"
trap 'rm -rf "$TOPDIR"' EXIT
mkdir -p "$TOPDIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS} \
         "$TOPDIR/payload/usr/bin" \
         "$TOPDIR/payload/usr/lib/tux-store" \
         "$TOPDIR/payload/usr/share/tux-store" \
         "$TOPDIR/payload/usr/share/applications"

install -m755 "$BIN_DIR/tux-store" "$TOPDIR/payload/usr/bin/tux-store"
install -m755 "$BIN_DIR"/libtux_*.so "$TOPDIR/payload/usr/lib/tux-store/"
# data/ already contains all backend trees (pacman/, apt/, dnf/) plus the
# shared scripts/.
cp -r data/. "$TOPDIR/payload/usr/share/tux-store/"
install -m644 packaging/tux-store.desktop \
  "$TOPDIR/payload/usr/share/applications/tux-store.desktop"
install -Dm644 packaging/penguin_bag_clean.svg \
  "$TOPDIR/payload/usr/share/icons/hicolor/scalable/apps/penguin_bag_clean.svg"

# ── 3. build the RPM from the staged payload ─────────────────────────────────
sed "s/@VERSION@/$VERSION/g" "$SPEC" > "$TOPDIR/SPECS/tux-store.spec"
rpmbuild -bb \
  --define "_topdir $TOPDIR" \
  --define "tux_payload $TOPDIR/payload" \
  "$TOPDIR/SPECS/tux-store.spec"

# ── 4. collect the result ────────────────────────────────────────────────────
mkdir -p "$OUT"
cp "$TOPDIR"/RPMS/*/*.rpm "$OUT/"
ls -la "$OUT"/*.rpm
