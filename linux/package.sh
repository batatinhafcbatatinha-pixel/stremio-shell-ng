#!/bin/sh
# Builds the portable Linux package: dist/stremio-fork-linux-x86_64.tar.gz
#   bin/stremio-fork                        the app
#   share/stremio-fork/web                  the stremio-web fork build (WEB=<folder>)
#   share/stremio-fork/server/{node,server.js,server-tuning.js}  the streaming server
# WebKitGTK 4.1 and libmpv come from the system (see the README).
set -eu
cd "$(dirname "$0")"
WEB=${WEB:-../../stremio-web/build}
NODE_VERSION=18.20.4
NODE_SHA256=592eb35c352c7c0c8c4b2ecf9c19d615e78de68c20b660eb74bd85f8c8395063
SERVER_VERSION=4.23.0
SERVER_SHA256=0a69dfdac6e08845bac3c33fe89c25f14c8c299d8f2bb2744576495a60dc43e8

check() { echo "$2  $1" | sha256sum -c --quiet - || { echo "SHA-256 mismatch: $1"; rm -f "$1"; exit 1; }; }

[ -f "$WEB/index.html" ] || { echo "No web build in $WEB (pnpm run build in stremio-web)"; exit 1; }
cargo build --release

mkdir -p build/downloads
NODE_TAR=build/downloads/node-v$NODE_VERSION-linux-x64.tar.xz
[ -f "$NODE_TAR" ] || curl -fsSL -o "$NODE_TAR" "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-x64.tar.xz"
check "$NODE_TAR" "$NODE_SHA256"
SERVER_JS=build/downloads/server-$SERVER_VERSION.js
[ -f "$SERVER_JS" ] || curl -fsSL -o "$SERVER_JS" "https://dl.strem.io/server/v$SERVER_VERSION/desktop/server.js"
check "$SERVER_JS" "$SERVER_SHA256"

OUT=build/stremio-fork
rm -rf "$OUT"
mkdir -p "$OUT/bin" "$OUT/share/stremio-fork/server" "$OUT/share/applications"
cp target/release/stremio-fork "$OUT/bin/"
cp -r "$WEB" "$OUT/share/stremio-fork/web"
find "$OUT/share/stremio-fork/web" -name '*.map' -delete
tar -xJf "$NODE_TAR" -O "node-v$NODE_VERSION-linux-x64/bin/node" > "$OUT/share/stremio-fork/server/node"
chmod +x "$OUT/share/stremio-fork/server/node"
cp "$SERVER_JS" "$OUT/share/stremio-fork/server/server.js"
cp ../server-tuning.js "$OUT/share/stremio-fork/server/"
cp ../images/stremio.png "$OUT/share/stremio-fork/icon.png"
cp stremio-fork.desktop "$OUT/share/applications/"
cp install.sh "$OUT/"

mkdir -p dist
tar -C build -czf dist/stremio-fork-linux-x86_64.tar.gz stremio-fork
(cd dist && sha256sum stremio-fork-linux-x86_64.tar.gz > SHA256SUMS.txt && cat SHA256SUMS.txt)
