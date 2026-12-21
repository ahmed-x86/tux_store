#!/bin/bash
set -e
BUILD_DIR="$HOME/.cache/tux-store-paper-desktop-id-1"
PKGNAME="paper-desktop"

PKGVER="${TUX_VAR_LATEST_VERSION:-}"
case "$PKGVER" in
    ""|unknown) PKGVER="0" ;;
esac

cd "$BUILD_DIR"

# ============ الأيقونات وملف desktop الأصلي (بدون فك البرنامج كله) ============
rm -rf extract icons
mkdir -p extract icons
(
    cd extract
    ../paper-desktop.AppImage --appimage-extract 'usr/share/icons/*' >/dev/null 2>&1 || true
    ../paper-desktop.AppImage --appimage-extract '*.desktop' >/dev/null 2>&1 || true
)

# كل المقاسات الرسمية، باسم موحّد
if [ -d extract/squashfs-root/usr/share/icons/hicolor ]; then
    while IFS= read -r -d '' src; do
        size="$(basename "$(dirname "$(dirname "$src")")")"
        install -Dm644 "$src" "icons/hicolor/$size/apps/$PKGNAME.${src##*.}"
    done < <(find extract/squashfs-root/usr/share/icons/hicolor -type f \
                 \( -path '*/apps/*.png' -o -path '*/apps/*.svg' \) -print0)
fi

# أكبر أيقونة PNG لمجلد pixmaps، وإن لم توجد فأيقونة الـ add-on
BIG="$(find icons -type f -name '*.png' | sort -V | tail -n1)"
cp "${BIG:-${TUX_ADDON_DIR:?}/../paper-desktop-id-1.png}" icon.png

# نأخذ من الملف الأصلي ما لا يمكن تخمينه: اسم النافذة وأنواع الروابط وخيارات التشغيل
ORIG="$(find extract/squashfs-root -maxdepth 1 -type f -name '*.desktop' 2>/dev/null | head -n1)"
field() { [ -n "$ORIG" ] && sed -n "s/^$1=//p" "$ORIG" | head -n1; }
WMCLASS="$(field StartupWMClass || true)"
MIME="$(field MimeType || true)"
FLAGS="$( (field Exec || true) | tr ' ' '\n' | grep -E '^--[A-Za-z0-9=_-]+$' | grep -vx -- '--no-sandbox' | tr '\n' ' ' || true)"
case ";$MIME" in
    *';x-scheme-handler/paper;'*) ;;
    *) MIME="${MIME:+${MIME%;};}x-scheme-handler/paper;" ;;
esac
rm -rf extract

cat > app.desktop <<DESKTOP
[Desktop Entry]
Type=Application
Name=Paper
GenericName=Design Tool
GenericName[ar]=أداة تصميم
Comment=Design canvas with an MCP server for AI agents
Comment[ar]=لوحة تصميم مع خادم MCP لوكلاء الذكاء الاصطناعي
Exec=/usr/bin/${PKGNAME} %U
TryExec=/usr/bin/${PKGNAME}
Icon=${PKGNAME}
Terminal=false
StartupNotify=true
StartupWMClass=${WMCLASS:-Paper}
MimeType=${MIME}
Categories=Graphics;
Keywords=paper;design;ui;mockup;canvas;mcp;تصميم;واجهات;
DESKTOP

# ============ كتابة PKGBUILD ============
cat > PKGBUILD <<EOF
pkgname=${PKGNAME}
pkgver=${PKGVER}
pkgrel=2
pkgdesc="Paper — design tool"
arch=('x86_64')
license=('custom')
depends=('fuse2' 'hicolor-icon-theme')
options=('!strip')

package() {
    # الـ AppImage نفسه كما هو، بدون فك
    install -Dm755 "\${srcdir}/../paper-desktop.AppImage" \\
        "\${pkgdir}/opt/${PKGNAME}/${PKGNAME}.AppImage"

    # الأيقونات: ثيم hicolor ثم pixmaps كاحتياط
    if [ -d "\${srcdir}/../icons/hicolor" ]; then
        install -d "\${pkgdir}/usr/share/icons"
        cp -r --no-preserve=ownership "\${srcdir}/../icons/hicolor" "\${pkgdir}/usr/share/icons/"
    fi
    install -Dm644 "\${srcdir}/../icon.png" "\${pkgdir}/usr/share/pixmaps/${PKGNAME}.png"

    # ملف الـ desktop
    install -Dm644 "\${srcdir}/../app.desktop" \\
        "\${pkgdir}/usr/share/applications/${PKGNAME}.desktop"

    # أمر تشغيل مباشر في /usr/bin
    install -d "\${pkgdir}/usr/bin"
    cat > "\${pkgdir}/usr/bin/${PKGNAME}" <<'WRAP'
#!/usr/bin/env bash
exec "/opt/${PKGNAME}/${PKGNAME}.AppImage" --no-sandbox ${FLAGS}"\$@"
WRAP
    chmod 755 "\${pkgdir}/usr/bin/${PKGNAME}"
}
EOF

# ============ البناء (لا يصح تشغيله كـ root) ============
# --nodeps: وإلا يفشل البناء لو fuse2 غير مثبت، و pacman -U يثبته لاحقاً
makepkg -f --nodeps --noconfirm
