#!/bin/bash
# Bangun .deb + AppImage + Flatpak MiniDeX (Linux x86_64).
# Prasyarat: packaging/dist/crosvm-linux-x86_64 sudah diunduh workflow,
# dpkg-deb, curl. Flatpak dibangun bila flatpak-builder tersedia.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION="${MINIDEX_VERSION:-0.2.0}"
OUT=packaging/out
mkdir -p "$OUT"
CROSVM=packaging/dist/crosvm-linux-x86_64
[ -x "$CROSVM" ] || { echo "crosvm tidak ada di $CROSVM" >&2; exit 1; }

# ---------- .deb ----------
DEB_ROOT=$(mktemp -d)
mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/usr/bin" "$DEB_ROOT/usr/lib/minidex" \
  "$DEB_ROOT/usr/share/applications" "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps" \
  "$DEB_ROOT/usr/share/doc/minidex"
install -m755 packaging/minidex-launcher.sh "$DEB_ROOT/usr/bin/minidex"
install -m755 "$CROSVM" "$DEB_ROOT/usr/lib/minidex/crosvm-linux-x86_64"
install -m644 packaging/minidex.desktop "$DEB_ROOT/usr/share/applications/minidex.desktop"
install -m644 packaging/minidex.svg "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/minidex.svg"
install -m644 packaging/README.md "$DEB_ROOT/usr/share/doc/minidex/README.md"
[ -f packaging/dist/manifest.json ] && install -m644 packaging/dist/manifest.json "$DEB_ROOT/usr/share/doc/minidex/manifest.json"
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: minidex
Version: $VERSION
Section: misc
Priority: optional
Architecture: amd64
Depends: curl, zstd
Maintainer: Ruselmi <https://github.com/Ruselmi/minidex-gpl>
Description: MiniDeX - Android 17 ultralight via crosvm
 Launcher + crosvm (KVM) untuk image Android 17 ultralight MiniDeX.
 Image diunduh saat pertama jalan dari GitHub Releases.
EOF
dpkg-deb --build --root-owner-group "$DEB_ROOT" "$OUT/minidex_${VERSION}_amd64.deb"
rm -rf "$DEB_ROOT"

# ---------- AppImage ----------
APPDIR=$(mktemp -d)/MiniDeX.AppDir
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib/minidex"
install -m755 packaging/minidex-launcher.sh "$APPDIR/usr/bin/minidex"
install -m755 "$CROSVM" "$APPDIR/usr/lib/minidex/crosvm-linux-x86_64"
install -m644 packaging/minidex.desktop "$APPDIR/minidex.desktop"
install -m644 packaging/minidex.svg "$APPDIR/minidex.svg"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/minidex" "$@"
EOF
chmod +x "$APPDIR/AppRun"
# launcher mencari crosvm relatif terhadap dirinya: usr/bin -> ../lib/minidex
TOOL=packaging/dist/appimagetool-x86_64.AppImage
if [ ! -x "$TOOL" ]; then
  curl -fL -o "$TOOL" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
  chmod +x "$TOOL"
fi
ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" "$OUT/MiniDeX-${VERSION}-x86_64.AppImage"

# ---------- Flatpak ----------
if command -v flatpak-builder >/dev/null 2>&1; then
  flatpak-builder --force-clean --repo=packaging/dist/flatpak-repo \
    packaging/dist/flatpak-build packaging/flatpak/io.github.Ruselmi.MiniDeX.yml
  flatpak build-bundle packaging/dist/flatpak-repo \
    "$OUT/MiniDeX-${VERSION}.flatpak" io.github.Ruselmi.MiniDeX
else
  echo "flatpak-builder tidak ada, Flatpak dilewati" >&2
fi

ls -lh "$OUT"
