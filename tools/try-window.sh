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

# Presses the keys that are written as Windows has them for SendKeys ($1) and as AppleScript has them
# ($2). On a Mac another program can come forward at any time, and would get them.
press() {
  if [ $system = macos ]; then
    in_front || fail "it cannot be brought to the front"
    osascript -e "tell application \"System Events\" to $2"
  else
    KEYS=$1 powershell -NoProfile -Command '
      Add-Type -AssemblyName System.Windows.Forms
      [System.Windows.Forms.SendKeys]::SendWait($env:KEYS)'
  fi
  sleep 2
}
types() { press "$1" "keystroke \"$1\""; }
enter() { press '~' 'key code 36'; }
escape() { press '{ESC}' 'key code 53'; }
# With Ctrl, which is the Command key on a Mac.
with_ctrl() { press "^$1" "keystroke \"$1\" using command down"; }

files=$work/Garden
mkdir -p "$files/Letters" "$files/Pictures" "$work/own"
printf '# The garden\n\nWhat grows where.\n' > "$files/Readme.md"
for name in Apples Beans Carrots Dill; do echo "$name" > "$files/$name.txt"; done
cp assets/maia.png "$files/Pictures/Flower.png"
own=$(native "$work/own")

fail() {
  echo "$1" >&2
  cat "$work/said" >&2
  find "$work/own" -name crash.log -exec cat {} + >&2
  shot failed || true
  kill "$running" 2> /dev/null || true
  exit 1
}

opens() {
  rm -rf "$work/ready"
  mkdir "$work/ready"
  RUNE_READY_DIR=$(native "$work/ready") HOME=$own USERPROFILE=$own APPDATA=$own LOCALAPPDATA=$own \
    "$program" ${1:+"$(native "$1")"} > "$work/said" 2>&1 &
  running=$!
  for _ in $(seq 120); do
    [ -z "$(ls "$work/ready")" ] || break
    kill -0 "$running" 2> /dev/null || fail "it ended before it drew anything"
    sleep 0.5
  done
  [ -n "$(ls "$work/ready")" ] || fail "nothing was drawn within a minute"
  cat "$work/ready"/*
  echo
  # Windows leaves a window behind the others when somebody types somewhere else just then. Whoever
  # pressed a key last may bring one forward.
  [ $system = macos ] || WINDOW=$(cat "/proc/$running/winpid") powershell -NoProfile -Command '
    $shell = New-Object -ComObject WScript.Shell
    $shell.SendKeys("%")
    $shell.AppActivate([int]$env:WINDOW)' > /dev/null
  sleep 3
  # When a program ends, macOS brings another one forward, which may be after this one has begun. Then
  # the keys would go to the Finder.
  [ $system = windows ] || in_front || fail "it cannot be brought to the front"
}

# Brings Maia to the front as a click on it does, and says so when it was not there.
in_front() {
  for _ in 1 2 3 4 5; do
    is=$(osascript -e "tell application \"System Events\" to get frontmost of \
      (first process whose unix id is $running)") || is=unknown
    [ "$is" != true ] || return 0
    echo "another program is in front of it: $is"
    osascript -e "tell application \"System Events\" to set frontmost of \
      (first process whose unix id is $running) to true" || true
    sleep 1
  done
  return 1
}

closes() {
  if [ $system = macos ]; then
    kill -TERM "$running"
  else
    # Without /F it only closes the window.
    MSYS2_ARG_CONV_EXCL='*' taskkill /PID "$(cat "/proc/$running/winpid")"
  fi
  goes
}

goes() {
  for _ in $(seq 40); do kill -0 "$running" 2> /dev/null || break; sleep 0.5; done
  kill -0 "$running" 2> /dev/null && fail "it did not go when asked"
  [ -z "$(find "$work/own" -name crash.log)" ] || fail "it crashed"
}

opens "$files"
shot welcome
closes

# From here on it has been welcomed.
if [ $system = macos ]; then data="$work/own/Library/Application Support/Maia/Data"
else data=$work/own/Maia/Data; fi
[ -d "$data" ] || fail "it kept nothing in $data"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
printf '{"seen_version": "%s"}' "$version" > "$data/userdata.json"

opens "$files"
shot files
types ca
shot filtered
escape
with_ctrl ,
shot options
escape
press '^+p' 'keystroke "p" using {command down, shift down}'
types 'terminal panel'
shot palette
enter
sleep 3
types 'echo hello'
enter
shot terminal
closes

opens "$files/Pictures"
press '{DOWN}' 'key code 125'
press ' ' 'key code 49'
shot picture
closes

# Without a folder it is the window that the next one takes after. It is ended here as a person ends
# it, and writes what it leaves on its way out.
if [ $system = macos ]; then state="$work/own/Library/Application Support/Maia/State"
else state=$work/own/Maia/State; fi
opens ''
sleep 3
rm -f "$state/session.json"
if [ $system = macos ]; then
  with_ctrl q
  goes
else
  closes
fi
[ -s "$state/session.json" ] || fail "it kept no session in $state"
rm -rf "$work"
echo "the window opened, listened, closed and was remembered"
