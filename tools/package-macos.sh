#!/bin/sh
# Packs Maia for macOS, into OUT: Maia-VERSION-macos-universal.dmg, which holds Maia.app and a link to
# the Applications folder to drag it on. The programs for Apple silicon and for Intel are joined into
# one. An image that lacks one of them is named after the other, and neither a release nor an update
# takes it.
# The signature is made here and names nobody (ad hoc), so macOS asks before the first start.
# Usage: tools/package-macos.sh VERSION OUT PROGRAM [PROGRAM]
set -eu
cd "$(dirname "$0")/.."
version=$1; out=$2; shift 2
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app=$work/disk/Maia.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
lipo -create "$@" -output "$app/MacOS/maia"
chmod 755 "$app/MacOS/maia"
# In the order of the alphabet: which comes first differs between versions of lipo.
for_what=$(lipo -archs "$app/MacOS/maia" | tr ' ' '\n' | sed '/^$/d' | sort | paste -s -d - -)
[ "$for_what" != arm64-x86_64 ] || for_what=universal
image=Maia-$version-macos-$for_what.dmg
sed "s/@VERSION@/$version/" packaging/macos/Info.plist > "$app/Info.plist"
plutil -lint "$app/Info.plist"
cp LICENSE "$app/Resources/LICENSE.txt"
cp assets/THIRD-PARTY-NOTICES.txt "$app/Resources/"

mkdir "$work/maia.iconset"
for size in 16 32 128 256; do
  sips -z "$size" "$size" assets/maia.png --out "$work/maia.iconset/icon_${size}x$size.png" > /dev/null
done
for size in 16 128; do
  double=$((size * 2))
  sips -z "$double" "$double" assets/maia.png --out "$work/maia.iconset/icon_${size}x$size@2x.png" > /dev/null
done
iconutil -c icns -o "$app/Resources/maia.icns" "$work/maia.iconset"

codesign --force --sign - "$work/disk/Maia.app"
codesign --verify --strict "$work/disk/Maia.app"
ln -s /Applications "$work/disk/Applications"
# macOS may still be looking into the new application, and then says that it is busy.
tries=1
until hdiutil create -ov -volname Maia -srcfolder "$work/disk" -format UDZO "$out/$image" > /dev/null; do
  [ "$tries" -lt 6 ] || exit 1
  tries=$((tries + 1))
  sleep 5
done
echo "dmg: $image"
