#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"
build="$root/target/rpm-build"
mkdir -p "$build/SOURCES"

case "${1:-service}" in
    service)
        cargo build --release --locked -p hatchhome-service
        cp target/release/hatchhome-service packaging/rpm/hatchhome.service README.md "$build/SOURCES/"
        package=hatchhome-service
        ;;
    cli)
        cargo build --release --locked -p hatchhome-cli
        cp target/release/hatchhome-cli LICENSE "$build/SOURCES/"
        package=hatchhome-cli
        ;;
    desktop)
        cargo build --release --locked -p hatchhome-desktop
        app_id=org.hatchhome.HatchHome
        host=$(rustc -vV | sed -n 's/^host: //p')
        license=$(cargo metadata --locked --format-version 1 --filter-platform "$host" |
            python3 -c 'import json, sys; from pathlib import Path; package = next(p for p in json.load(sys.stdin)["packages"] if p["name"] == "slint"); print(Path(package["manifest_path"]).parent / "LICENSES/LicenseRef-Slint-Royalty-free-2.0.md")')
        desktop-file-validate "packaging/flatpak/$app_id.desktop"
        cp target/release/hatchhome-desktop "packaging/flatpak/$app_id.desktop" \
            "packaging/flatpak/$app_id.metainfo.xml" "$license" "$build/SOURCES/"
        tar -cf "$build/SOURCES/hatchhome-icons.tar" -C packaging/flatpak/icons .
        package=hatchhome-desktop
        ;;
    *)
        printf '%s\n' "Usage: $0 [service|cli|desktop]" >&2
        exit 2
        ;;
esac

rpmbuild -bb --define "_topdir $build" "packaging/rpm/$package.spec"
