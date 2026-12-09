#!/bin/sh
# Builds the macOS app, universal (Apple Silicon and Intel), unsigned:
# dist/stremio-fork-macos.zip with "Stremio Fork.app" inside:
#   Contents/Resources/web            the stremio-web fork build (WEB=<folder>)
#   Contents/Resources/server/{node,server.js,server-tuning.js}  the streaming server
# Needs Xcode, xcodegen and the Rust targets (build-core.sh).
set -eu
cd "$(dirname "$0")"
WEB=${WEB:-../../stremio-web/build}
NODE_VERSION=18.20.4
NODE_ARM64_SHA256=aca5b568cc2a7e918037f05168634a921d88f43882c92a01b4ef5e39d0b89414
NODE_X64_SHA256=7d2eb630b66bb39b9cf6bb12b35de833e2445797f2ddc9bcae714e63e75181ca
SERVER_VERSION=4.23.0
SERVER_SHA256=0a69dfdac6e08845bac3c33fe89c25f14c8c299d8f2bb2744576495a60dc43e8

check() { echo "$2  $1" | shasum -a 256 -c --quiet - || { echo "SHA-256 mismatch: $1"; rm -f "$1"; exit 1; }; }

[ -f "$WEB/index.html" ] || { echo "No web build in $WEB (pnpm run build in stremio-web)"; exit 1; }
sh build-core.sh

rm -rf web && cp -R "$WEB" web && find web -name '*.map' -delete

mkdir -p build/downloads server
for arch in arm64 x64; do
    tarball=build/downloads/node-v$NODE_VERSION-darwin-$arch.tar.gz
    [ -f "$tarball" ] || curl -fsSL -o "$tarball" "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-darwin-$arch.tar.gz"
    if [ "$arch" = arm64 ]; then check "$tarball" "$NODE_ARM64_SHA256"; else check "$tarball" "$NODE_X64_SHA256"; fi
    tar -xzf "$tarball" -O "node-v$NODE_VERSION-darwin-$arch/bin/node" > "build/node-$arch"
done
lipo -create build/node-arm64 build/node-x64 -output server/node
chmod +x server/node
SERVER_JS=build/downloads/server-$SERVER_VERSION.js
[ -f "$SERVER_JS" ] || curl -fsSL -o "$SERVER_JS" "https://dl.strem.io/server/v$SERVER_VERSION/desktop/server.js"
check "$SERVER_JS" "$SERVER_SHA256"
cp "$SERVER_JS" server/server.js
cp ../server-tuning.js server/

# The icon, from the same picture as the Linux app's.
mkdir -p Resources build/AppIcon.iconset
for size in 16 32 128 256 512; do
    sips -z $size $size ../images/stremio.png --out "build/AppIcon.iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double ../images/stremio.png --out "build/AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns build/AppIcon.iconset -o Resources/AppIcon.icns

xcodegen generate
set -o pipefail 2>/dev/null || true
xcodebuild -project StremioFork.xcodeproj -scheme StremioFork -configuration Release \
    -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" build | tail -40

APP="build/DerivedData/Build/Products/Release/Stremio Fork.app"
[ -d "$APP" ] || { echo "No app built"; exit 1; }
# Ad hoc signature: Apple Silicon runs nothing unsigned. Not notarized, so
# the first opening goes through right click > Open (see the README).
codesign --force --deep --sign - "$APP"

mkdir -p dist
rm -f dist/stremio-fork-macos.zip
ditto -c -k --keepParent "$APP" dist/stremio-fork-macos.zip
(cd dist && shasum -a 256 stremio-fork-macos.zip > SHA256SUMS.txt && cat SHA256SUMS.txt)
