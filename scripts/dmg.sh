#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
scripts/package-macos.sh release
version=$(plutil -extract CFBundleShortVersionString raw target/CraftPack.app/Contents/Info.plist)
file="CraftPack-v$version-arm64.dmg"
mkdir -p dist
dmgbuild -s scripts/dmg.py CraftPack "dist/$file"
hdiutil verify "dist/$file"
cd dist
shasum -a 256 "$file" > SHA256SUMS.txt
