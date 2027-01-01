#!/bin/sh
# Opens the disk image for macOS, copies Maia out of it as a person would, starts it and checks what
# it is made of.
# Usage: tools/try-dmg.sh IMAGE.DMG VERSION
set -eu
image=$1; version=$2
work=$(mktemp -d)
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/disk" "$image"
trap 'hdiutil detach -quiet "$work/disk" || true; rm -rf "$work"' EXIT
[ "$(readlink "$work/disk/Applications")" = /Applications ]
cp -R "$work/disk/Maia.app" "$work/"
codesign --verify --deep --strict "$work/Maia.app"
program=$work/Maia.app/Contents/MacOS/maia
[ "$(lipo -archs "$program" | tr ' ' '\n' | sort | tr '\n' ' ')" = "arm64 x86_64 " ]
"$program" --version | grep -qx "maia $version"
# The half for Macs with Intel, where this one can run it.
if arch -x86_64 /usr/bin/true 2> /dev/null; then
  arch -x86_64 "$program" --version | grep -qx "maia $version"
else
  echo "the half for Intel was not started: there is no Rosetta here"
fi
[ "$(plutil -extract CFBundleShortVersionString raw "$work/Maia.app/Contents/Info.plist")" = "$version" ]
# Only what every Mac has.
if otool -L "$program" | tail -n +2 | grep -vE '^\s*(/usr/lib/|/System/Library/)|architecture'; then
  echo "it needs libraries that a Mac does not have" >&2
  exit 1
fi
# That the menus at the top of the screen are there shows only in a window, so this is for a machine
# that nobody sits at.
if [ -n "${CI:-}" ]; then
  mkdir "$work/home"
  HOME=$work/home "$program" "$work/home" &
  maia=$!
  menus=
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 2
    menus=$(osascript -e 'tell application "System Events" to get name of menu bar items of menu bar 1 of process "maia"' || true)
    case $menus in *File*Edit*View*Go*Tools*Window*Help*) break ;; esac
  done
  kill "$maia"
  case $menus in
    *File*Edit*View*Go*Tools*Window*Help*) ;;
    *) echo "the menus at the top of the screen are: $menus" >&2; exit 1 ;;
  esac
fi
echo "Maia.app runs from the disk image"
