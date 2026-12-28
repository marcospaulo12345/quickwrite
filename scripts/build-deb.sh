#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

APP_ID="io.github.marcospaulo12345.QuickWrite"
PKG_NAME="quickwrite"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' crates/quickwrite-daemon/Cargo.toml | head -n 1)"
ARCH="$(dpkg --print-architecture)"

if [[ -z "$VERSION" ]]; then
  echo "error: failed to read version from crates/quickwrite-daemon/Cargo.toml" >&2
  exit 1
fi

echo "==> [1/4] Building frontend production bundle (Vite)..."
pnpm build

echo "==> [2/4] Building stripped release binaries (quickwrite + quickwrite-settings)..."
cargo build --release -p quickwrite-daemon
cargo build --release -p quickwrite-settings --features custom-protocol

DESKTOP_SRC="desktop/${APP_ID}.desktop"
echo "==> [3/4] Validating desktop entry (${DESKTOP_SRC})..."
desktop-file-validate "$DESKTOP_SRC"

OUT_DIR="target/debian"
STAGE_DIR="${OUT_DIR}/pkg-root"
DEB_PATH="${OUT_DIR}/${PKG_NAME}_${VERSION}_${ARCH}.deb"

rm -rf "$STAGE_DIR"
mkdir -p \
  "${STAGE_DIR}/DEBIAN" \
  "${STAGE_DIR}/usr/bin" \
  "${STAGE_DIR}/usr/share/applications" \
  "${STAGE_DIR}/usr/share/icons/hicolor/32x32/apps" \
  "${STAGE_DIR}/usr/share/icons/hicolor/128x128/apps" \
  "${STAGE_DIR}/usr/share/icons/hicolor/256x256/apps"

install -m 0755 target/release/quickwrite "${STAGE_DIR}/usr/bin/quickwrite"
install -m 0755 target/release/quickwrite-settings "${STAGE_DIR}/usr/bin/quickwrite-settings"
install -m 0644 "$DESKTOP_SRC" "${STAGE_DIR}/usr/share/applications/${APP_ID}.desktop"

install -m 0644 src-tauri/icons/32x32.png \
  "${STAGE_DIR}/usr/share/icons/hicolor/32x32/apps/${APP_ID}.png"
install -m 0644 src-tauri/icons/128x128.png \
  "${STAGE_DIR}/usr/share/icons/hicolor/128x128/apps/${APP_ID}.png"
install -m 0644 src-tauri/icons/128x128@2x.png \
  "${STAGE_DIR}/usr/share/icons/hicolor/256x256/apps/${APP_ID}.png"

INSTALLED_SIZE_KB="$(du -sk "${STAGE_DIR}/usr" | awk '{print $1}')"

cat > "${STAGE_DIR}/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Installed-Size: ${INSTALLED_SIZE_KB}
Maintainer: Marcos Paulo <marcospaulo12345@users.noreply.github.com>
Homepage: https://github.com/marcospaulo12345/quickwrite
Depends: libc6, libgcc-s1, libssl3t64 | libssl3, libgtk-3-0t64 | libgtk-3-0, libwebkit2gtk-4.1-0, libsoup-3.0-0, libglib2.0-0t64 | libglib2.0-0, xdg-desktop-portal
Recommends: xdg-desktop-portal-gnome, gnome-keyring
Description: Lightweight AI writing and translation utility for Ubuntu GNOME Wayland
 QuickWrite runs a lightweight pure-Rust background daemon (StatusNotifierItem
 tray + XDG GlobalShortcuts, RemoteDesktop/libei, and Portal Clipboard) paired
 with an on-demand Tauri 2 Settings UI that exits completely when closed.
 Supports surgical PT->EN translation, Brazilian Portuguese proofreading,
 same-language prompt improvement, deterministic code/URL masking, and safe
 explicit clipboard mode for terminals.
EOF

cat > "${STAGE_DIR}/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF

cat > "${STAGE_DIR}/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF

find "$STAGE_DIR" -type d -exec chmod 0755 {} +
chmod 0644 "${STAGE_DIR}/DEBIAN/control"
chmod 0755 "${STAGE_DIR}/DEBIAN/postinst" "${STAGE_DIR}/DEBIAN/postrm"

echo "==> [4/4] Packaging ${DEB_PATH}..."
dpkg-deb --root-owner-group --build "$STAGE_DIR" "$DEB_PATH"

echo ""
echo "==> Package metadata:"
dpkg-deb -I "$DEB_PATH"
echo ""
echo "==> Package contents:"
dpkg-deb -c "$DEB_PATH"
echo ""
ls -lh "$DEB_PATH" target/release/quickwrite target/release/quickwrite-settings
sha256sum "$DEB_PATH"

