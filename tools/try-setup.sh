#!/bin/sh
# Installs Maia with its Windows installer, starts it, takes it away again, and fails when that
# changed anything it should not have: what starts with Windows, file types, PATH, services, tasks,
# Explorer's extensions, or a trace of Maia that is left. For a computer that may be thrown away, in
# Git Bash.
# Usage: tools/try-setup.sh SETUP.EXE VERSION
set -eu
export MSYS2_ARG_CONV_EXCL='*'
setup=$1; version=$2
work=$(mktemp -d)
folder=$(cygpath "$LOCALAPPDATA")/Programs/Maia
shortcut=$(cygpath "$APPDATA")/Microsoft/Windows/"Start Menu"/Programs/Maia.lnk
entry='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia'

keys() { reg query "$1" /s 2> /dev/null || true; }

# Everything through which a program can put itself into other people's business.
sensitive() {
  for hive in HKCU HKLM; do
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\Run"
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce"
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\ShellIconOverlayIdentifiers"
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects"
    keys "$hive\\Software\\RegisteredApplications"
  done
  # Without the names that Windows remembers of texts it has shown.
  keys 'HKCU\Software\Classes' | grep -vE 'MuiCache|^ +@' || true
  keys 'HKCU\Environment'
  keys 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts'
  keys 'HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths'
  keys 'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  reg query 'HKLM\SYSTEM\CurrentControlSet\Services' | sort
  schtasks /query /fo csv /nh | cut -d, -f1 | sort -u
  ls "$(cygpath "$APPDATA")/Microsoft/Windows/Start Menu/Programs/Startup"
}

# Where the name of Maia stands in the registry of this person. Windows keeps lists of its own of
# what was started; those are not ours to write or to clean.
traces() {
  reg query HKCU /s /f Maia 2> /dev/null | grep -i maia \
    | grep -viE 'MuiCache|UserAssist|AppCompatFlags|FeatureUsage|SessionInfo|SearchSettings' || true
}

# An empty line for a key with nothing in it: Windows makes that one when a first program comes.
installed() {
  reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall' 2> /dev/null | grep '[^[:space:]]' || true
}

sensitive > "$work/before"; installed > "$work/apps-before"; traces > "$work/traces-before"

"$setup" /S
for file in maia.exe LICENSE.txt THIRD-PARTY-NOTICES.txt uninstall.exe; do
  [ -f "$folder/$file" ] || { echo "not installed: $file" >&2; exit 1; }
done
[ "$(ls "$folder" | wc -l)" -eq 4 ]
[ -f "$shortcut" ]
"$folder/maia.exe" --version | tr -d '\r' | grep -qx "maia $version"
reg query "$entry" /v DisplayVersion | grep -q "$version"
sensitive > "$work/during"
diff "$work/before" "$work/during"

# Once more over itself, as an update does.
"$setup" /S
"$folder/maia.exe" --version | tr -d '\r' | grep -qx "maia $version"

# A file of somebody else is not taken away with it.
echo mine > "$folder/mine.txt"
"$folder/uninstall.exe" /S
# The uninstaller goes on from a copy of itself.
for _ in $(seq 60); do [ -f "$folder/uninstall.exe" ] || break; sleep 1; done
[ "$(ls "$folder")" = mine.txt ]
rm "$folder/mine.txt"
rmdir "$folder"
[ ! -e "$shortcut" ]

sensitive > "$work/after"; installed > "$work/apps-after"; traces > "$work/traces-after"
diff "$work/before" "$work/after"
diff "$work/apps-before" "$work/apps-after"
diff "$work/traces-before" "$work/traces-after"
rm -rf "$work"
echo "installed, updated and removed without a trace"
