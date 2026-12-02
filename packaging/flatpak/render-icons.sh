#!/bin/sh
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
logo="$here/../../crates/hatchhome-desktop/ui/assets/hatchhome.svg"
output=${1:-"$here/icons"}
app_id=org.hatchhome.HatchHome

install -Dm644 "$logo" "$output/scalable/apps/$app_id.svg"
for size in 16 32 48 64 128 256; do
    directory="$output/${size}x${size}/apps"
    mkdir -p "$directory"
    magick -background none "$logo" -resize "${size}x${size}" -strip \
        "PNG32:$directory/$app_id.png"
done
