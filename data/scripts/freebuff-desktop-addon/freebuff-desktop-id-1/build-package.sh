#!/bin/bash
# Build a pacman package from the downloaded AppImage.
# The AppImage is unpacked without FUSE, so the package does not need fuse2.

set -euo pipefail

work="$HOME/.cache/freebuff-desktop-build"
cd "$work"

if [ ! -f Freebuff.AppImage ]; then
  echo "The AppImage is missing. Download it again."
  exit 1
fi

ver=$(sed -n 's/^Freebuff-\([0-9][0-9.]*\)-linux-x86_64\.AppImage$/\1/p' asset-name 2>/dev/null || true)
if [ -z "${ver:-}" ]; then
  echo "Cannot read the version from the AppImage name."
  exit 1
fi

cat > PKGBUILD <<PKGBUILD_EOF
pkgname=freebuff-desktop
pkgver=$ver
pkgrel=1
pkgdesc="Freebuff desktop app, repacked from the official AppImage"
arch=('x86_64')
url="https://freebuff.com"
license=('Apache-2.0')
depends=('gtk3' 'nss' 'libcups' 'alsa-lib' 'dbus' 'mesa' 'libxkbcommon' 'systemd-libs' 'xdg-utils')
options=('!strip' '!debug')
source=("Freebuff.AppImage")
sha512sums=('SKIP')

package() {
  cd "\$srcdir"

  chmod +x Freebuff.AppImage
  ./Freebuff.AppImage --appimage-extract > /dev/null

  install -d "\$pkgdir/opt/freebuff"
  cp -a squashfs-root/. "\$pkgdir/opt/freebuff/"
  chmod 755 "\$pkgdir/opt/freebuff/AppRun"
  if [ -f "\$pkgdir/opt/freebuff/freebuff" ]; then
    chmod 755 "\$pkgdir/opt/freebuff/freebuff"
  fi

  install -d "\$pkgdir/usr/bin"
  ln -s /opt/freebuff/AppRun "\$pkgdir/usr/bin/freebuff-desktop"

  install -Dm644 squashfs-root/usr/share/icons/hicolor/512x512/apps/freebuff.png \\
    "\$pkgdir/usr/share/icons/hicolor/512x512/apps/freebuff.png"

  install -d "\$pkgdir/usr/share/applications"
  cat > "\$pkgdir/usr/share/applications/freebuff.desktop" <<'DESKTOP_EOF'
[Desktop Entry]
Type=Application
Name=Freebuff
Comment=Freebuff desktop app
Exec=/opt/freebuff/AppRun --no-sandbox %U
Icon=freebuff
Terminal=false
Categories=Development;
DESKTOP_EOF
}
PKGBUILD_EOF

echo "Building freebuff-desktop $ver…"
makepkg -f --nodeps --noconfirm --nocheck

pkg=$(ls -t freebuff-desktop-*.pkg.tar.zst 2>/dev/null | head -n 1 || true)
if [ -z "${pkg:-}" ]; then
  echo "makepkg did not make a package."
  exit 1
fi

echo "Built $work/$pkg"
echo "TUX_PROGRESS=85"
