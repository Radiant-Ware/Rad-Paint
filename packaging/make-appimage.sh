#!/bin/sh
# Build a Linux AppImage from a release binary.
#
#   cargo build --release
#   packaging/make-appimage.sh [path/to/rad_paint]
#
# Needs appimagetool on PATH (or APPIMAGETOOL=/path/to/appimagetool). If your
# system will not run FUSE, use `appimagetool --appimage-extract-and-run`, or
# extract it once and point APPIMAGETOOL at the extracted AppRun.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
binary=${1:-"$root/target/release/rad_paint"}
version=${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)}
if [ -z "$version" ]; then
    echo "could not read the version from Cargo.toml" >&2
    exit 1
fi
arch=${ARCH:-x86_64}
appdir="$root/target/appimage/RadPaint.AppDir"

if [ ! -x "$binary" ]; then
    echo "no binary at $binary; run: cargo build --release" >&2
    exit 1
fi

rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" \
         "$appdir/usr/share/applications" \
         "$appdir/usr/share/icons/hicolor/scalable/apps"

install -m 755 "$binary" "$appdir/usr/bin/rad-paint"
install -m 644 "$root/packaging/rad-paint.desktop" \
    "$appdir/usr/share/applications/rad-paint.desktop"
install -m 644 "$root/packaging/rad-paint.svg" \
    "$appdir/usr/share/icons/hicolor/scalable/apps/rad-paint.svg"
ln -s usr/bin/rad-paint "$appdir/AppRun"
ln -s usr/share/applications/rad-paint.desktop "$appdir/rad-paint.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/rad-paint.svg "$appdir/rad-paint.svg"
ln -s usr/share/icons/hicolor/scalable/apps/rad-paint.svg "$appdir/.DirIcon"

tool=${APPIMAGETOOL:-appimagetool}
if ! command -v "$tool" >/dev/null 2>&1; then
    echo "appimagetool not found; install it or set APPIMAGETOOL" >&2
    exit 1
fi

ARCH="$arch" "$tool" "$appdir" "$root/target/release/RadPaint-$version-$arch.AppImage"
