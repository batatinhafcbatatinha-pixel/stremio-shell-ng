#!/bin/sh
# Builds the Rust core (stremio-mobile/core: the Web UI server and proxy and
# the player protocol) as a universal static library, build/core/. The
# commit is the one the Linux app uses (linux/Cargo.toml), so both desktop
# apps speak the same protocol. Needs Xcode and the Rust targets
# aarch64-apple-darwin and x86_64-apple-darwin.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
rev=$(sed -n 's/.*stremio-mobile", rev = "\([0-9a-f]*\)".*/\1/p' "$here/../linux/Cargo.toml")
[ -n "$rev" ] || { echo "No stremio-mobile rev in linux/Cargo.toml"; exit 1; }
src="$here/build/stremio-mobile"
if [ ! -d "$src/.git" ]; then
    git init -q "$src"
    git -C "$src" remote add origin https://github.com/batatinhafcbatatinha-pixel/stremio-mobile
fi
git -C "$src" fetch -q --depth 1 origin "$rev"
git -C "$src" checkout -q --force FETCH_HEAD

cd "$src/core"
export MACOSX_DEPLOYMENT_TARGET=12.0
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo rustc --lib --release --target "$target" --crate-type staticlib
done
mkdir -p "$here/build/core"
lipo -create \
    target/aarch64-apple-darwin/release/libstremio_mobile.a \
    target/x86_64-apple-darwin/release/libstremio_mobile.a \
    -output "$here/build/core/libstremio_mobile.a"
