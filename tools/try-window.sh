#!/bin/sh
# Opens a real window of Maia on Windows (in Git Bash) or macOS, types into it, takes pictures of the
# screen and closes it as a person would. Fails when no picture is drawn within a minute, when it does
# not go when asked, or when it leaves a crash log. It has a made-up home and files of its own.
# On Linux tools/window.sh does more.
# Usage: tools/try-window.sh PROGRAM OUT   pictures go to the folder OUT
set -eu
program=$1; out=$2
mkdir -p "$out"
work=$(mktemp -d)

case "$(uname -s)" in
  Darwin) system=macos ;;
  *) system=windows ;;
esac

native() { if [ $system = windows ]; then cygpath -w "$1"; else printf '%s' "$1"; fi; }

shot() {
  if [ $system = macos ]; then
    screencapture -x "$out/$1.png"
  else
    SHOT=$(native "$out/$1.png") powershell -NoProfile -Command '
      Add-Type -AssemblyName System.Windows.Forms, System.Drawing
      $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
      $picture = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
      $canvas = [System.Drawing.Graphics]::FromImage($picture)
      $canvas.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
      $picture.Save($env:SHOT)'
  fi
}

types() {
  if [ $system = macos ]; then
    osascript -e "tell application \"System Events\" to keystroke \"$1\""
  else
    KEYS=$1 powershell -NoProfile -Command '
      Add-Type -AssemblyName System.Windows.Forms
      [System.Windows.Forms.SendKeys]::SendWait($env:KEYS)'
  fi
  sleep 2
}

files=$work/Garden
mkdir -p "$files/Letters" "$files/Pictures" "$work/ready" "$work/home"
printf '# The garden\n\nWhat grows where.\n' > "$files/Readme.md"
for name in Apples Beans Carrots Dill; do echo "$name" > "$files/$name.txt"; done
cp assets/maia.png "$files/Pictures/Flower.png"

RUNE_READY_DIR=$(native "$work/ready") HOME=$(native "$work/home") \
  XDG_CONFIG_HOME=$(native "$work/home/config") XDG_DATA_HOME=$(native "$work/home/data") \
  XDG_STATE_HOME=$(native "$work/home/state") XDG_CACHE_HOME=$(native "$work/home/cache") \
  "$program" "$(native "$files")" > "$work/said" 2>&1 &
running=$!

fail() {
  echo "$1" >&2
  cat "$work/said" >&2
  find "$work/home" -name crash.log -exec cat {} + >&2
  shot failed || true
  kill "$running" 2> /dev/null || true
  exit 1
}

for _ in $(seq 120); do
  [ -z "$(ls "$work/ready")" ] || break
  kill -0 "$running" 2> /dev/null || fail "it ended before it drew anything"
  sleep 0.5
done
[ -n "$(ls "$work/ready")" ] || fail "nothing was drawn within a minute"
cat "$work/ready"/*
echo
sleep 3
shot window
types ca
shot filtered

if [ $system = macos ]; then
  kill -TERM "$running"
else
  # Without /F it only closes the window.
  MSYS2_ARG_CONV_EXCL='*' taskkill /PID "$(cat "/proc/$running/winpid")"
fi
for _ in $(seq 40); do kill -0 "$running" 2> /dev/null || break; sleep 0.5; done
kill -0 "$running" 2> /dev/null && fail "it did not go when asked"
[ -z "$(find "$work/home" -name crash.log)" ] || fail "it crashed"
rm -rf "$work"
echo "the window opened, listened and closed"
