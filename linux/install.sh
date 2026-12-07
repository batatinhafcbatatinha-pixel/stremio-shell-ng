#!/bin/sh
# Installs this folder for the current user (~/.local), with a menu entry.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
DEST=${DEST:-$HOME/.local}
mkdir -p "$DEST/bin" "$DEST/share/applications" "$DEST/share/icons/hicolor/256x256/apps"
rm -rf "$DEST/share/stremio-fork"
cp -r "$HERE/share/stremio-fork" "$DEST/share/"
cp "$HERE/bin/stremio-fork" "$DEST/bin/"
cp "$HERE/share/applications/stremio-fork.desktop" "$DEST/share/applications/"
[ -f "$HERE/share/stremio-fork/icon.png" ] && cp "$HERE/share/stremio-fork/icon.png" "$DEST/share/icons/hicolor/256x256/apps/stremio-fork.png"
echo "Instalado em $DEST. Abra pelo menu (Stremio Fork) ou rode: stremio-fork"
