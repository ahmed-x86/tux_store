#!/bin/bash
# Build a pacman package that wraps the Freebuff AppImage as-is.
# The AppImage is installed untouched in /opt; only the icon and the
# .desktop file are read out of it (pattern extraction, never a full unpack),
# so the build needs far less space and cannot fail on a huge extraction.

set -euo pipefail

BUILD_DIR="$HOME/.cache/freebuff-desktop-build"
PKGNAME="freebuff-desktop"
APPIMAGE="$BUILD_DIR/Freebuff.AppImage"

# A local AppImage picked by the user replaces the downloaded one.
if [ "${TUX_VAR_METHOD:-download}" = "local" ] && [ -n "${TUX_VAR_APPIMAGE_FILE:-}" ]; then
  if [ ! -f "$TUX_VAR_APPIMAGE_FILE" ]; then
    echo "The AppImage file was not found: $TUX_VAR_APPIMAGE_FILE"
    exit 1
  fi
  rm -rf "$BUILD_DIR"
  mkdir -p "$BUILD_DIR"
  cp -- "$TUX_VAR_APPIMAGE_FILE" "$APPIMAGE"
else
  mkdir -p "$BUILD_DIR"
fi

cd "$BUILD_DIR"

if [ ! -f "$APPIMAGE" ]; then
  echo "The AppImage is missing. Download it again."
  exit 1
fi

PKGVER="${TUX_VAR_LATEST_VERSION:-}"
case "$PKGVER" in
  ""|unknown) PKGVER="0" ;;
esac

# ---- read the icon and the .desktop file out of the AppImage ----
# Only matching files are extracted, not the whole application.
rm -rf extract
mkdir -p extract
cp "$APPIMAGE" extract/app.AppImage
(
  cd extract
  chmod +x app.AppImage
  ./app.AppImage --appimage-extract '*.desktop' >/dev/null 2>&1 || true
  ./app.AppImage --appimage-extract '*.png' >/dev/null 2>&1 || true
  ./app.AppImage --appimage-extract '*.svg' >/dev/null 2>&1 || true
)

ICON_SRC="$(find extract/squashfs-root -type f -iname '*.png' -printf '%s %p\n' 2>/dev/null | sort -rn | head -n1 | cut -d' ' -f2- || true)"
if [ -z "$ICON_SRC" ]; then
  ICON_SRC="$(find extract/squashfs-root -type f -iname '*.svg' -printf '%s %p\n' 2>/dev/null | sort -rn | head -n1 | cut -d' ' -f2- || true)"
fi
DESKTOP_SRC="$(find extract/squashfs-root -type f -iname '*.desktop' 2>/dev/null | head -n1 || true)"

if [ -n "$ICON_SRC" ]; then
  ICON_EXT="${ICON_SRC##*.}"
  cp "$ICON_SRC" "icon.$ICON_EXT"
fi

if [ -n "$DESKTOP_SRC" ]; then
  cp "$DESKTOP_SRC" app.desktop
else
  # No .desktop inside the AppImage: write a minimal one ourselves.
  cat > app.desktop <<'DESKTOP_EOF'
[Desktop Entry]
Type=Application
Name=Freebuff
Comment=Freebuff desktop app
Exec=freebuff-desktop %U
Icon=freebuff-desktop
Terminal=false
Categories=Development;
DESKTOP_EOF
fi

rm -rf extract
rm -f "${PKGNAME}"-*.pkg.tar.zst

# ---- write the PKGBUILD ----
cat > PKGBUILD <<PKGBUILD_EOF
pkgname=${PKGNAME}
pkgver=${PKGVER}
pkgrel=1
pkgdesc="Freebuff desktop app, repacked from the official AppImage"
arch=('x86_64')
url="https://freebuff.com"
license=('Apache-2.0')
depends=('gtk3' 'nss' 'libcups' 'alsa-lib' 'dbus' 'mesa' 'libxkbcommon' 'systemd-libs' 'xdg-utils' 'fuse2')
options=('!strip' '!debug')

package() {
  # The AppImage itself, untouched (no unpacking).
  install -Dm755 "\${srcdir}/../Freebuff.AppImage" \\
    "\${pkgdir}/opt/${PKGNAME}/${PKGNAME}.AppImage"

  # Icon, when the AppImage has one.
  if [ -f "\${srcdir}/../icon.png" ]; then
    install -Dm644 "\${srcdir}/../icon.png" \\
      "\${pkgdir}/usr/share/pixmaps/${PKGNAME}.png"
  fi
  if [ -f "\${srcdir}/../icon.svg" ]; then
    install -Dm644 "\${srcdir}/../icon.svg" \\
      "\${pkgdir}/usr/share/pixmaps/${PKGNAME}.svg"
  fi

  # Menu entry taken from the AppImage, fixed to point at our wrapper.
  install -Dm644 "\${srcdir}/../app.desktop" \\
    "\${pkgdir}/usr/share/applications/${PKGNAME}.desktop"
  sed -i "s|^Exec=.*|Exec=/usr/bin/${PKGNAME} %U|" \\
    "\${pkgdir}/usr/share/applications/${PKGNAME}.desktop"
  sed -i "s|^TryExec=.*|TryExec=/usr/bin/${PKGNAME}|" \\
    "\${pkgdir}/usr/share/applications/${PKGNAME}.desktop"
  sed -i "s|^Icon=.*|Icon=${PKGNAME}|" \\
    "\${pkgdir}/usr/share/applications/${PKGNAME}.desktop"

  # The command that starts the AppImage.
  install -d "\${pkgdir}/usr/bin"
  cat > "\${pkgdir}/usr/bin/${PKGNAME}" <<'WRAP'
#!/usr/bin/env bash
exec "/opt/${PKGNAME}/${PKGNAME}.AppImage" --no-sandbox "\$@"
WRAP
  chmod 755 "\${pkgdir}/usr/bin/${PKGNAME}"
}
PKGBUILD_EOF

# ---- build (must not run as root) ----
echo "Building ${PKGNAME} ${PKGVER}…"
makepkg -f --nodeps --noconfirm --nocheck

pkg=$(ls -t "${PKGNAME}"-*.pkg.tar.zst 2>/dev/null | head -n 1 || true)
if [ -z "${pkg:-}" ]; then
  echo "makepkg did not make a package."
  exit 1
fi

echo "Built $BUILD_DIR/$pkg"
echo "TUX_PROGRESS=85"
