#!/usr/bin/env bash
# Build the portable tarball and the .deb INSIDE an Ubuntu 22.04 container.
#
# Usage (inside the container, from the repository root):
#   VERSION=0.18.0 OUT=/work/dist ./packaging/build-portable.sh
#
# The build deliberately selects the `portable` backend bundle (no libalpm): the `libalpm` Cargo
# feature is off, so neither the host nor any libtux_*.so links libalpm, and
# only the Direct engine is compiled in. Ubuntu 22.04's glibc 2.35 is the
# compatibility baseline (see DOCS/PORTABLE_LINUX_BUILD.md).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)}"
OUT="${OUT:-dist}"
TARGET_DIR="${CARGO_TARGET_DIR:-target/ubuntu}"
# Custom Cargo profiles get their own directory: profile "dist" -> <target>/dist.
BIN_DIR="$TARGET_DIR/dist"
NAME="tux-store-${VERSION}-x86_64-linux"
STAGE_ROOT="$(mktemp -d)"
STAGE="$STAGE_ROOT/$NAME"

echo "== building portable Tux Store $VERSION (glibc baseline: $(ldd --version | head -1))"
echo "== cargo target: $TARGET_DIR (binaries in $BIN_DIR)"

CARGO_TARGET_DIR="$TARGET_DIR" \
  cargo build --profile dist --workspace --no-default-features --features tux-prime-package-manager/portable

mkdir -p "$STAGE"
install -m755 "$BIN_DIR/tux-store" "$STAGE/"
install -m755 "$BIN_DIR"/libtux_*.so "$STAGE/"
# data/ already contains all backend trees (pacman/, apt/, dnf/) plus the
# shared scripts/.
cp -r data "$STAGE/data"
cp LICENSE README.md "$STAGE/"

mkdir -p "$OUT"
tar -C "$STAGE_ROOT" -czf "$OUT/${NAME}.tar.gz" "$NAME"
echo "== wrote $OUT/${NAME}.tar.gz"

# ── .deb package ────────────────────────────────────────────────────────────
DEB_ROOT="$STAGE_ROOT/tux-store_${VERSION}_amd64"
mkdir -p "$DEB_ROOT/DEBIAN" \
         "$DEB_ROOT/usr/bin" \
         "$DEB_ROOT/usr/lib/tux-store" \
         "$DEB_ROOT/usr/share/tux-store" \
         "$DEB_ROOT/usr/share/applications"

install -m755 "$BIN_DIR/tux-store" "$DEB_ROOT/usr/bin/tux-store"
install -m755 "$BIN_DIR"/libtux_*.so "$DEB_ROOT/usr/lib/tux-store/"
# data/ already contains all backend trees (pacman/, apt/, dnf/) plus the
# shared scripts/.
cp -r data/. "$DEB_ROOT/usr/share/tux-store/"
install -m644 packaging/tux-store.desktop "$DEB_ROOT/usr/share/applications/tux-store.desktop"
install -Dm644 packaging/penguin_bag_clean.svg \
  "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/penguin_bag_clean.svg"
install -Dm644 LICENSE "$DEB_ROOT/usr/share/doc/tux-store/copyright" 2>/dev/null || \
  { mkdir -p "$DEB_ROOT/usr/share/doc/tux-store"; cp LICENSE "$DEB_ROOT/usr/share/doc/tux-store/copyright"; }

cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: tux-store
Version: $VERSION
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Tux Store Team <tux-store@example.com>
Depends: libc6 (>= 2.35), libgcc-s1, libfontconfig1, curl, xdg-utils, polkit, util-linux
Description: native Linux software store (Rust + Slint)
 A lightweight app-store style front end for package managers. This portable
 build includes the apt and dnf adapters (which shell out to apt/dnf/rpm) and
 the standalone add-on scripts. It has no libalpm engine; Arch Linux users
 should use the .pkg.tar.zst package, which includes the pacman / libalpm
 adapters.
EOF

cat > "$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database /usr/share/applications || true
EOF
cat > "$DEB_ROOT/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database /usr/share/applications || true
EOF
chmod 755 "$DEB_ROOT/DEBIAN/postinst" "$DEB_ROOT/DEBIAN/postrm"

dpkg-deb --build --root-owner-group "$DEB_ROOT" "$OUT/tux-store_${VERSION}_amd64.deb"
echo "== wrote $OUT/tux-store_${VERSION}_amd64.deb"

"$ROOT/packaging/check-portable.sh" "$BIN_DIR"

rm -rf "$STAGE_ROOT"
echo "== portable artifacts ready in $OUT"
