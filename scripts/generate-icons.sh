#!/bin/sh
# Regenerate the desktop, web and macOS assets from the 1024 px master.
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
set_dir="$work/CraftPack.iconset"
mkdir "$set_dir"
for points in 16 32 128 256 512; do
    for scale in 1 2; do
        pixels=$((points * scale))
        suffix=""
        if [ "$scale" = 2 ]; then suffix="@2x"; fi
        sips -z "$pixels" "$pixels" assets/craftpack.png \
            --out "$set_dir/icon_${points}x${points}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$set_dir" -o assets/CraftPack.icns
cp "$set_dir/icon_256x256.png" assets/icon.png
cp "$set_dir/icon_32x32.png" assets/favicon.png
rm "$set_dir"/icon_*.png
rmdir "$set_dir" "$work"
