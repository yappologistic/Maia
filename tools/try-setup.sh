#!/bin/sh
# Installs Maia with its Windows installer, starts it, takes it away again, and fails when that
# changed anything it should not have: what starts with Windows, file types, PATH, services, tasks,
# Explorer's extensions, or a trace of Maia that is left. It fails as well when something of somebody
# else's was overwritten or deleted on the way. For a computer that may be thrown away, in Git Bash.
# Usage: tools/try-setup.sh SETUP.EXE VERSION
set -eu
export MSYS2_ARG_CONV_EXCL='*'
setup=$1; version=$2
work=$(mktemp -d)
folder=$(cygpath "$LOCALAPPDATA")/Programs/Maia
shortcut=$(cygpath "$APPDATA")/Microsoft/Windows/"Start Menu"/Programs/Maia.lnk
other=$work/other
entry='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia'

# All below a key, a value to a line with its key before it.
keys() {
  { reg query "$@" 2> /dev/null || true; } | tr -d '\r' \
    | awk '/^HKEY_/ { key = $0; print key; next } NF { print key " |" $0 }'
}

# Without what Windows writes for the apps of its store, which it brings up to date when it likes:
# their packages, the numbers it gives them, and names of links that no command stands under. What
# is said of a kind of file stands on lines of its own, so those with only its name say nothing.
without_store() {
  grep -vE '\\Classes\\(Extensions\\ContractId|PackagedCom|AppX[0-9a-z]{32})($|[\\ ])' \
    | grep -vE '\\Classes\\\.[^\\ ]+(\\OpenWithProgids)?$' \
    | grep -vE '\\Classes\\(windowsdefender|ms-[a-z-]+)($| \|)' \
    | grep -vE '\\RegisteredApplications\\PackagedApps |\|    AppX[0-9a-z]{32}    ' || true
}

# The names under which programs are registered for kinds of files, and those that a kind of file
# names itself: Windows has some there that nothing is registered under.
kinds() {
  reg query HKCR | tr -d '\r' | sed 's/^HKEY_CLASSES_ROOT\\//'
  powershell -NoProfile -Command '
    Get-ChildItem Registry::HKEY_CLASSES_ROOT | Where-Object PSChildName -like ".*" | ForEach-Object {
      $_.GetValue("")
      $list = $_.OpenSubKey("OpenWithProgids")
      if ($list) { $list.GetValueNames() }
    }' | tr -d '\r'
}

# Without the lists in which Windows writes for each kind of file which of the programs that are there
# could open it. It fills them when it likes, on a new computer for minutes. Only names that were
# there before Maia came are left out: a new one is seen, and so is a choice of the person.
without_lists() {
  awk -v names="$work/kinds" '
    BEGIN { while ((getline name < names) > 0) known[tolower(name)] = 1 }
    /^[^|]*\\Explorer\\FileExts\\\.[^\\|]+(\\OpenWithProgids)?$/ { next }
    /\\Explorer\\FileExts\\\.[^\\|]+\\OpenWithProgids \|/ {
      name = $0; sub(/^[^|]*\|    /, "", name); sub(/    REG_[A-Z_]+.*$/, "", name)
      if (tolower(name) in known) next
    }
    { print }'
}

# Everything through which a program can put itself into other people's business.
sensitive() { everywhere | without_store | without_lists; }

everywhere() {
  for hive in HKCU HKLM; do
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\Run" /s
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce" /s
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\ShellIconOverlayIdentifiers" /s
    keys "$hive\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects" /s
    keys "$hive\\Software\\RegisteredApplications" /s
  done
  # Without what Windows itself remembers there, of texts it has shown for one, and of icons that
  # programs of the computer put beside the clock meanwhile. No kind of file and no extension is
  # registered in those parts.
  keys 'HKCU\Software\Classes' /s | grep -vF 'Software\Classes\Local Settings' \
    | grep -vE 'Software\\Classes\\AppUserModelId($|\\NotifyIconGeneratedAumid_)' || true
  keys 'HKCU\Environment' /s
  keys 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts' /s
  keys 'HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths' /s
  keys 'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' /s
  reg query 'HKLM\SYSTEM\CurrentControlSet\Services' | sort
  schtasks /query /fo csv /nh | cut -d, -f1 | sort -u
  ls "$(cygpath "$APPDATA")/Microsoft/Windows/Start Menu/Programs/Startup"
}

# Where the name of Maia stands in the registry of this person. Windows keeps lists of its own of
# what was started and what is in the start menu; those are not ours to write or to clean.
traces() {
  keys HKCU /s /f Maia | grep -i maia \
    | grep -viE 'MuiCache|UserAssist|AppCompatFlags|FeatureUsage|SessionInfo|SearchSettings' \
    | grep -vF -e 'Microsoft\Windows\CurrentVersion\Start\' \
      -e 'Microsoft\Windows\CurrentVersion\UFH\SHC' || true
}

# The programs of this person. The key itself is made by Windows when a first one comes.
installed() { keys 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall' | grep -F 'Uninstall\' || true; }

for place in "$folder" "$shortcut"; do
  [ ! -e "$place" ] || { echo "$place is there already: try this on another computer" >&2; exit 1; }
done
kinds > "$work/kinds"
grep -qx txtfile "$work/kinds"
sensitive > "$work/before"; installed > "$work/apps-before"; traces > "$work/traces-before"

# What belongs to another program of the same name is left alone, and nothing is installed.
mkdir -p "$folder" "$other"
for place in "$folder/maia.exe" "$shortcut"; do
  echo theirs > "$place"
  if "$setup" /S; then echo "installed over $place" >&2; exit 1; fi
  [ "$(cat "$place")" = theirs ]
  rm "$place"
  [ -z "$(ls "$folder")" ]
done
installed > "$work/apps-refused"
diff "$work/apps-before" "$work/apps-refused"

# Another folder is not written to, also when the command line names one.
echo mine > "$other/LICENSE.txt"
"$setup" /S "/D=$(cygpath -w "$other")"
[ "$(ls "$other")" = LICENSE.txt ]
[ "$(cat "$other/LICENSE.txt")" = mine ]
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

# When something else holds the new program open, as a virus scanner does, the old one stays and works.
powershell -NoProfile -Command "\$file = [IO.File]::Open('$(cygpath -w "$folder")\\maia.new',
  'OpenOrCreate', 'Read', 'ReadWrite'); Start-Sleep 30" &
holder=$!
for _ in $(seq 60); do [ ! -f "$folder/maia.new" ] || break; sleep 1; done
if "$setup" /S; then echo "a program that is held was replaced" >&2; exit 1; fi
"$folder/maia.exe" --version | tr -d '\r' | grep -qx "maia $version"
wait "$holder"
"$setup" /S
[ "$(ls "$folder" | wc -l)" -eq 4 ]

# A file of somebody else is not taken away with it.
echo mine > "$folder/mine.txt"
# Nor is one from the folder that the uninstaller was copied to.
cp "$folder/uninstall.exe" "$other/"
"$other/uninstall.exe" /S
# The uninstaller goes on from a copy of itself.
for _ in $(seq 60); do [ -f "$folder/uninstall.exe" ] || break; sleep 1; done
[ "$(ls "$folder")" = mine.txt ]
[ "$(cat "$other/LICENSE.txt")" = mine ]
rm "$folder/mine.txt"
rmdir "$folder"
[ ! -e "$shortcut" ]

sensitive > "$work/after"; installed > "$work/apps-after"; traces > "$work/traces-after"
diff "$work/before" "$work/after"
diff "$work/apps-before" "$work/apps-after"
diff "$work/traces-before" "$work/traces-after"
rm -rf "$work"
echo "installed, updated and removed without a trace"
