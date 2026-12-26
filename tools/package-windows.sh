#!/bin/sh
# Packs dist/maia.exe (tools/build.sh makes it) for Windows, into OUT:
#   Maia-VERSION-windows-ARCH-setup.exe  installs it for one person, without an administrator
#   Maia-VERSION-windows-ARCH.zip        the program alone: unpack it anywhere, delete it when done
# Needs makensis, zip and ImageMagick, so it runs on Linux as well.
# Usage: tools/package-windows.sh VERSION ARCH [OUT]   ARCH is x86_64 or aarch64.
set -eu
cd "$(dirname "$0")/.."
version=$1; arch=$2; out=${3:-out}
[ -f dist/maia.exe ] || { echo "no dist/maia.exe: run tools/build.sh first" >&2; exit 1; }
case "$arch" in x86_64 | aarch64) ;; *) echo "unknown arch $arch" >&2; exit 1 ;; esac
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
name=Maia-$version-windows-$arch

mkdir "$work/$name"
cp dist/maia.exe "$work/$name/maia.exe"
# Notepad of older Windows wants its own line ends.
for text in LICENSE assets/THIRD-PARTY-NOTICES.txt; do
  sed 's/\r*$/\r/' "$text" > "$work/$name/$(basename "$text" .txt).txt"
done
rm -f "$out/$name.zip"
(cd "$work" && zip -q -X -9 -r "$out/$name.zip" "$name")
echo "zip: $name.zip"

convert=$(command -v magick || command -v convert)
"$convert" assets/maia.png -define icon:auto-resize=256,64,48,40,32,24,20,16 "$work/$name/maia.ico"
makensis -V2 -WX -INPUTCHARSET UTF8 -DVERSION="$version" -DNUMBERS="${version%%-*}.0" \
  -DSOURCE="$work/$name" -DOUTFILE="$out/$name-setup.exe" packaging/windows/setup.nsi
echo "installer: $name-setup.exe"
