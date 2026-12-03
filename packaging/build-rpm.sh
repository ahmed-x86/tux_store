#!/usr/bin/env bash
# Build the Fedora/RHEL-family .rpm INSIDE a fedora container.
#
# Usage (inside the container, from the repository root):
#   VERSION=0.17.0 OUT=/work/dist ./packaging/build-rpm.sh
#
# Mirrors what packaging/build-portable.sh does for the .deb/tarball:
#   - cargo build --profile dist --no-default-features (no libalpm engine,
#     glibc 2.35 baseline) — the smallest binary, same as the other jobs;
#   - packs the source tree into an rpmbuild source tarball and runs
#     rpmbuild on packaging/tux-store.spec with @VERSION@ substituted;
#   - ships /usr/bin/tux-store, the libtux_*.so modules in /usr/lib/tux-store
#     (the path the host loader probes as <exe>/../lib/tux-store) and the
#     data/data_apt/data_dnf trees in /usr/share/tux-store.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)}"
OUT="${OUT:-dist}"
TARGET_DIR="${CARGO_TARGET_DIR:-target/fedora}"
SPEC="packaging/tux-store.spec"

echo "== building Fedora RPM for Tux Store $VERSION"
echo "== glibc: $(ldd --version | head -1)"

# ── 1. compile with the same flags as the portable build ────────────────────
CARGO_TARGET_DIR="$TARGET_DIR" \
  cargo build --profile dist --workspace --no-default-features

# ── 2. prepare an rpmbuild tree ──────────────────────────────────────────────
TOPDIR="$(mktemp -d)"
trap 'rm -rf "$TOPDIR"' EXIT
mkdir -p "$TOPDIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}

SRC_NAME="tux-store-$VERSION"
SRC_PKG="$TOPDIR/SOURCES/$SRC_NAME"
mkdir -p "$SRC_PKG"
# Everything the %install stage needs (same trees the other packagers ship).
for item in Cargo.toml Cargo.lock build.sh Makefile README.md LICENSE \
            packaging data data_apt data_dnf crates; do
  cp -r "$item" "$SRC_PKG/"
done
tar -C "$TOPDIR/SOURCES" -czf "$TOPDIR/SOURCES/$SRC_PKG.tar.gz" "$SRC_NAME"

# Substitute the version placeholder, then run rpmbuild.
sed "s/@VERSION@/$VERSION/g" "$SPEC" > "$TOPDIR/SPECS/tux-store.spec"
rpmbuild -bb --define "_topdir $TOPDIR" "$TOPDIR/SPECS/tux-store.spec"

# ── 3. collect the result ───────────────────────────────────────────────────
mkdir -p "$OUT"
cp "$TOPDIR"/RPMS/x86_64/*tux-store*.rpm "$OUT/"
ls -la "$OUT"/*.rpm
