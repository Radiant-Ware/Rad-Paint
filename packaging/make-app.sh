#!/bin/sh
# Build "Rad Paint.app" (and a zip of it) on macOS.
#
#   packaging/make-app.sh
#
# Needs a Rust toolchain and the Xcode command line tools (for the linker and
# iconutil). The bundle is ad-hoc signed, which is enough to run it locally; a
# release needs a Developer ID signature and notarisation.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
if [ -z "$version" ]; then
    echo "could not read the version from Cargo.toml" >&2
    exit 1
fi
arch=$(uname -m)
appdir="$root/target/macos/Rad Paint.app"
zip="$root/target/macos/RadPaint-$version-macos-$arch.zip"

cargo build --release --manifest-path "$root/Cargo.toml"

rm -rf "$appdir"
mkdir -p "$appdir/Contents/MacOS" "$appdir/Contents/Resources"
install -m 755 "$root/target/release/rad_paint" "$appdir/Contents/MacOS/rad_paint"
sed "s/@VERSION@/$version/g" "$root/packaging/Info.plist" \
    > "$appdir/Contents/Info.plist"

(cd "$root" && cargo run --quiet --release --example iconset)
iconutil -c icns "$root/target/RadPaint.iconset" \
    -o "$appdir/Contents/Resources/rad-paint.icns"

codesign --force --sign - "$appdir" 2>/dev/null \
    || echo "ad-hoc signing skipped" >&2

rm -f "$zip"
ditto -c -k --norsrc --noextattr --keepParent "$appdir" "$zip"

echo "wrote $appdir"
echo "wrote $zip"
