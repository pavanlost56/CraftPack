#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
app=target/CraftPack.app
case "${1:-release}" in
    debug) cargo build --locked ;;
    release)
        export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
        cargo build --locked --release --target aarch64-apple-darwin
        ;;
    *) echo 'Use debug or release' >&2; exit 2 ;;
esac
work=$(mktemp -d target/bundle.XXXXXX)
bundle="$work/CraftPack.app/Contents"
mkdir -p "$bundle/MacOS" "$bundle/Resources"
cp assets/CraftPack.icns LICENSE "$bundle/Resources/"
python3 scripts/notices.py > "$bundle/Resources/ThirdPartyNotices.txt"
cat > "$bundle/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>CraftPack</string>
<key>CFBundleIconFile</key><string>CraftPack.icns</string>
<key>CFBundleIdentifier</key><string>local.craftpack.desktop</string>
<key>CFBundleName</key><string>CraftPack</string>
<key>CFBundleDisplayName</key><string>CraftPack</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>Archive</string>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
<key>CFBundleTypeExtensions</key><array>
<string>zip</string><string>rar</string><string>7z</string><string>tar</string>
<string>tgz</string><string>tbz</string><string>tbz2</string><string>txz</string><string>tzst</string>
<string>gz</string><string>bz2</string><string>xz</string><string>zst</string>
</array></dict></array>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$bundle/Info.plist"
exe="$bundle/MacOS/CraftPack"
if [ "${1:-release}" = debug ]; then
    cp target/debug/craftpack "$exe"
else
    cp target/aarch64-apple-darwin/release/craftpack "$exe"
    test "$(lipo -archs "$exe")" = arm64
fi
chmod 755 "$exe"
codesign --force --sign - "$work/CraftPack.app"
codesign --verify --strict --all-architectures "$work/CraftPack.app"
if [ -e "$app" ]; then mv "$app" "$work/previous.app"; fi
mv "$work/CraftPack.app" "$app"
