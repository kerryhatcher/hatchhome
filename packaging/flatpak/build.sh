#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
app_id=org.hatchhome.HatchHome
runtime=org.freedesktop.Platform
sdk=org.freedesktop.Sdk
branch=25.08
arch=$(flatpak --default-arch)
rust_sdk=$(flatpak info --show-location "org.freedesktop.Sdk.Extension.rust-stable//$branch")
output="$root/target/flatpak"
cache="$root/target/flatpak-cargo/$arch-$branch"
mkdir -p "$output" "$cache"

work=$(mktemp -d "$root/target/flatpak-build.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
source_dir="$work/source"
build_dir="$work/build"
mkdir -p "$source_dir/vendor"
cp "$root/Cargo.toml" "$root/Cargo.lock" "$source_dir/"
cp -Rp "$root/crates" "$source_dir/"
cp -R "$root/vendor/zigbee-host" "$source_dir/vendor/"

flatpak build-init "$build_dir" "$app_id" "$sdk" "$runtime" "$branch"
flatpak build --share=network --die-with-parent \
    --bind-mount="/run/hatchhome-source=$source_dir" \
    --bind-mount="/run/hatchhome-cargo=$cache" \
    --bind-mount="/run/hatchhome-rust=$rust_sdk/files" \
    --env=CARGO_HOME=/run/hatchhome-cargo \
    --env=CARGO_TARGET_DIR=/run/hatchhome-cargo/target \
    --env=CARGO_PROFILE_RELEASE_STRIP=symbols \
    --build-dir=/run/hatchhome-source "$build_dir" sh -eu -c '
        export PATH="/run/hatchhome-rust/bin:$PATH"
        exec cargo build --release --locked -p hatchhome-desktop
    '

files="$build_dir/files"
install -Dm755 "$cache/target/release/hatchhome-desktop" "$files/bin/hatchhome-desktop"
install -Dm644 "$root/packaging/flatpak/$app_id.desktop" "$files/share/applications/$app_id.desktop"
install -Dm644 "$root/packaging/flatpak/$app_id.metainfo.xml" "$files/share/metainfo/$app_id.metainfo.xml"
"$root/packaging/flatpak/render-icons.sh" "$files/share/icons/hicolor"

flatpak build-finish "$build_dir" --command=hatchhome-desktop \
    --socket=wayland --socket=fallback-x11 --share=ipc --device=dri \
    --filesystem=xdg-run/hatchhome:ro
flatpak build-export "$work/repo" "$build_dir" stable
bundle="$output/HatchHome-$arch.flatpak"
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    "$work/repo" "$work/HatchHome.flatpak" "$app_id" stable
mv "$work/HatchHome.flatpak" "$bundle"
printf '%s\n' "$bundle"
