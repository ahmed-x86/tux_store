#!/bin/bash
# Build a pacman package that wraps the Freebuff AppImage as-is.
# The AppImage is installed untouched in /opt; only the icons are
# read out of it (pattern extraction, never a full unpack),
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

# ---- take the official icons out of the AppImage ----
# The icon at the AppImage root is only a symlink into usr/share/icons, so the
# whole icon folder has to be extracted, not just "*.png".
rm -rf extract icons
mkdir -p extract icons
chmod +x "$APPIMAGE"
( cd extract && "$APPIMAGE" --appimage-extract 'usr/share/icons/*' >/dev/null 2>&1 ) || true

if [ -d extract/squashfs-root/usr/share/icons/hicolor ]; then
  while IFS= read -r -d '' src; do
    size="$(basename "$(dirname "$(dirname "$src")")")"   # e.g. 512x512
    install -Dm644 "$src" "icons/hicolor/$size/apps/$PKGNAME.${src##*.}"
  done < <(find extract/squashfs-root/usr/share/icons/hicolor -type f \
             \( -path '*/apps/*.png' -o -path '*/apps/*.svg' \) -print0)
fi

# Fallback: the icon shipped with this add-on, so the app is never left without one.
if [ -z "$(find icons -type f -print -quit)" ]; then
  install -Dm644 "${TUX_ADDON_DIR:?}/../freebuff-desktop-id-1.png" \
    "icons/hicolor/512x512/apps/$PKGNAME.png"
fi
rm -rf extract

# ---- the menu entry ----
# StartupWMClass and MimeType are the values of the official entry: the first
# links the open window to this icon, the second lets freebuff:// links (sign in)
# open the app.
cat > app.desktop <<'DESKTOP_EOF'
[Desktop Entry]
Type=Application
Name=Freebuff
GenericName=AI Coding Agent
GenericName[ar]=مساعد برمجة ذكي
Comment=Free AI coding agent for your desktop
Comment[ar]=مساعد برمجة مجاني بالذكاء الاصطناعي
Exec=/usr/bin/freebuff-desktop %U
TryExec=/usr/bin/freebuff-desktop
Icon=freebuff-desktop
Terminal=false
StartupNotify=true
StartupWMClass=Freebuff
MimeType=x-scheme-handler/freebuff;
Categories=Development;
Keywords=ai;agent;code;coding;freebuff;برمجة;ذكاء;
DESKTOP_EOF

# An old per-user entry or icon would hide the new system ones.
rm -f "$HOME/.local/share/applications/freebuff-desktop.desktop" \
      "$HOME/.local/share/icons/hicolor/512x512/apps/freebuff-desktop.png"

rm -f "${PKGNAME}"-*.pkg.tar.zst

# ---- write the PKGBUILD ----
cat > PKGBUILD <<PKGBUILD_EOF
pkgname=${PKGNAME}
pkgver=${PKGVER}
pkgrel=2
pkgdesc="Freebuff desktop app, repacked from the official AppImage"
arch=('x86_64')
url="https://freebuff.com"
license=('Apache-2.0')
depends=('gtk3' 'nss' 'libcups' 'alsa-lib' 'dbus' 'mesa' 'libxkbcommon' 'systemd-libs' 'xdg-utils' 'fuse2' 'hicolor-icon-theme')
options=('!strip' '!debug')

package() {
  # The AppImage itself, untouched (no unpacking).
  install -Dm755 "\${srcdir}/../Freebuff.AppImage" \\
    "\${pkgdir}/opt/${PKGNAME}/${PKGNAME}.AppImage"

  # Icons: the hicolor theme, plus pixmaps as a last resort.
  install -d "\${pkgdir}/usr/share/icons"
  cp -r --no-preserve=ownership "\${srcdir}/../icons/hicolor" "\${pkgdir}/usr/share/icons/"
  local icon
  icon="\$(find "\${srcdir}/../icons" -type f -name '*.png' | sort -V | tail -n1)"
  if [ -n "\$icon" ]; then
    install -Dm644 "\$icon" "\${pkgdir}/usr/share/pixmaps/${PKGNAME}.png"
  fi

  # Menu entry.
  install -Dm644 "\${srcdir}/../app.desktop" \\
    "\${pkgdir}/usr/share/applications/${PKGNAME}.desktop"

  # The command that starts the AppImage.
  install -d "\${pkgdir}/usr/bin"
  cat > "\${pkgdir}/usr/bin/${PKGNAME}" <<'WRAP'
#!/usr/bin/env bash
exec "/opt/${PKGNAME}/${PKGNAME}.AppImage" --no-sandbox --ozone-platform-hint=auto "\$@"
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
