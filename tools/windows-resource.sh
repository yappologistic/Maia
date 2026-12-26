#!/bin/sh
# Makes OUT/maia.res, what Windows shows of maia.exe (packaging/windows/maia.rc), and OUT/maia.ico.
# Needs ImageMagick, and rc.exe from the Windows SDK or windres.
# Usage: tools/windows-resource.sh OUT
set -eu
cd "$(dirname "$0")/.."
out=$1
mkdir -p "$out"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
numbers=$(printf '%s' "${version%%-*}" | tr . ,),0
printf '#define MAIA_VERSION "%s"\n#define MAIA_NUMBERS %s\n' "$version" "$numbers" > "$out/version.h"
cp packaging/windows/maia.rc packaging/windows/maia.exe.manifest "$out/"
convert=$(command -v magick || command -v convert)
"$convert" assets/maia.png -define icon:auto-resize=256,64,48,40,32,24,20,16 "$out/maia.ico"

cd "$out"
if command -v windres > /dev/null; then
  windres -O res -o maia.res maia.rc
else
  rc=$(find "/c/Program Files (x86)/Windows Kits/10/bin" -path '*/x64/rc.exe' | sort -V | tail -1)
  [ -n "$rc" ] || { echo "no rc.exe: the Windows SDK is missing" >&2; exit 1; }
  # Git Bash would take /fo for a folder.
  MSYS2_ARG_CONV_EXCL='*' "$rc" /nologo /fo maia.res maia.rc
fi
