#!/bin/sh
# A real window of Maia on a screen of its own, for trying a change by hand or from a script. It has
# an empty home, no network and no session bus, and is never on the desktop of whoever runs it.
#
#   tools/window.sh start [PATH]   opens PATH, a folder that already is in target/window/home
#   tools/window.sh key KEYS...    presses keys, as xdotool names them: ctrl+p Down Return
#   tools/window.sh type TEXT      types TEXT
#   tools/window.sh mouse ARGS...  what xdotool takes: mousemove 200 150 click 1
#   tools/window.sh shot NAME      target/window/shots/NAME.png
#   tools/window.sh stop           closes it
#
#   MAIA_BIN=...       another program than target/release/maia
#   MAIA_NO_VULKAN=1   as on a computer without a graphics driver
#
# Needs bubblewrap, Xvfb, xdotool and ImageMagick.
set -eu
root=$(dirname "$(dirname "$(readlink -f "$0")")")
work=$root/target/window
screen=${MAIA_SCREEN:-:97}
program=${MAIA_BIN:-$root/target/release/maia}
home=/home/someone

ends() {
  [ -f "$work/$1.pid" ] || return 0
  kill "$(cat "$work/$1.pid")" 2>/dev/null || true
  rm -f "$work/$1.pid"
}

case "${1:-}" in
start)
  shift
  mkdir -p "$work/home" "$work/shots" "$work/run"
  chmod 700 "$work/run"
  Xvfb "$screen" -screen 0 "${MAIA_SIZE:-1440x900}x24" >/dev/null 2>&1 &
  echo $! >"$work/screen.pid"
  sleep 1
  drivers=
  [ -z "${MAIA_NO_VULKAN:-}" ] || drivers="--setenv VK_DRIVER_FILES /nowhere"
  # shellcheck disable=SC2086
  bwrap --ro-bind / / --dev-bind /dev /dev --proc /proc --tmpfs /tmp --tmpfs /home \
    --bind "$work/home" "$home" --bind "$work/run" /tmp/run --ro-bind /tmp/.X11-unix /tmp/.X11-unix \
    --ro-bind "$program" /tmp/maia --unshare-net --unshare-pid --die-with-parent --clearenv \
    --setenv HOME "$home" --setenv PATH /usr/bin:/bin --setenv LANG C.UTF-8 --setenv DISPLAY "$screen" \
    --setenv XDG_RUNTIME_DIR /tmp/run $drivers --chdir "$home" \
    /tmp/maia "$@" >"$work/log" 2>&1 &
  echo $! >"$work/window.pid"
  ;;
key)
  shift
  DISPLAY=$screen xdotool key "$@"
  ;;
type)
  DISPLAY=$screen xdotool type --delay 40 "$2"
  ;;
mouse)
  shift
  DISPLAY=$screen xdotool "$@"
  ;;
shot)
  DISPLAY=$screen import -window root "$work/shots/$2.png"
  echo "$work/shots/$2.png"
  ;;
stop)
  ends window
  ends screen
  ;;
*)
  sed -n '2,17s/^# \{0,1\}//p' "$0"
  exit 1
  ;;
esac
