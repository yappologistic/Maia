#!/bin/bash
# Installs Maia with its Windows installer, starts it, takes it away again, and fails when that
# changed anything it should not have: what starts with Windows, file types, PATH, services, tasks,
# Explorer's extensions, or a trace of Maia that is left. It fails as well when something of somebody
# else's was overwritten or deleted on the way. Then has folders open in Maia and gives them back, by
# Maia, by the uninstaller and by hand as docs/platforms.md says it.
# For a computer that may be thrown away, in Git Bash.
# Usage: tools/try-setup.sh SETUP.EXE VERSION
set -Eeu
# Most checks here say nothing when they fail.
trap 'echo "stopped at line $LINENO: $BASH_COMMAND" >&2' ERR
root=$(cd "$(dirname "$0")/.." && pwd)
export MSYS2_ARG_CONV_EXCL='*'
setup=$1; version=$2
work=$(mktemp -d)
folder=$(cygpath "$LOCALAPPDATA")/Programs/Maia
shortcut=$(cygpath "$APPDATA")/Microsoft/Windows/"Start Menu"/Programs/Maia.lnk
other=$work/other
entry='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia'

# All below a key, a value to a line with its key before it. While Windows writes there, `reg` can give an
# entry twice and leave the end out. So it is read until two readings in a row are the same, and
# for twenty more at most: what is different after those is compared as it is.
keys() {
  local was now
  was=$(read_keys "$@")
  for _ in $(seq 20); do
    now=$(read_keys "$@")
    [ "$now" != "$was" ] || break
    was=$now
    sleep 1
  done
  [ -z "$now" ] || printf '%s\n' "$now"
}

read_keys() {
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
  # Without what Windows itself remembers there, of texts it has shown for one, of notifications, and
  # of icons that programs of the computer put beside the clock meanwhile. No kind of file and no extension is
  # registered in those parts.
  keys 'HKCU\Software\Classes' /s | grep -vF 'Software\Classes\Local Settings' \
    | grep -vE 'Software\\Classes\\(NotificationData($| \|)|AppUserModelId($|\\NotifyIconGeneratedAumid_))' || true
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

# Takes Maia away with the uninstaller at $1, which goes on from a copy of itself.
uninstall() {
  "$1" /S
  for _ in $(seq 60); do [ -f "$folder/uninstall.exe" ] || break; sleep 1; done
  [ ! -f "$folder/uninstall.exe" ]
}

for place in "$folder" "$shortcut"; do
  [ ! -e "$place" ] || { echo "$place is there already: try this on another computer" >&2; exit 1; }
done
kinds > "$work/kinds"
# Every Windows has this one, where Windows 11 has no "txtfile" any more.
grep -qx exefile "$work/kinds"
[ "$(wc -l < "$work/kinds")" -gt 100 ]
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

# The same with the uninstaller: a Maia beside an older one would open folders that nobody gives back.
echo older > "$folder/uninstall.exe"
reg add "$entry" /v DisplayVersion /d 0.0.1 /f
powershell -NoProfile -Command "\$file = [IO.File]::Open('$(cygpath -w "$folder")\\uninstall.exe',
  'Open', 'Read', 'Read'); New-Item '$(cygpath -w "$work")\\held'; Start-Sleep 30" &
holder=$!
for _ in $(seq 60); do [ ! -f "$work/held" ] || break; sleep 1; done
if "$setup" /S; then echo "it was installed beside an older uninstaller" >&2; exit 1; fi
[ "$(cat "$folder/uninstall.exe")" = older ]
reg query "$entry" /v DisplayVersion | grep -qF 0.0.1
[ ! -e "$folder/uninstall.new" ]
wait "$holder"
"$setup" /S
[ "$(ls "$folder" | wc -l)" -eq 4 ]

# A file of somebody else is not taken away with it.
echo mine > "$folder/mine.txt"
# Nor is one from the folder that the uninstaller was copied to.
cp "$folder/uninstall.exe" "$other/"
uninstall "$other/uninstall.exe"
[ "$(ls "$folder")" = mine.txt ]
[ "$(cat "$other/LICENSE.txt")" = mine ]
rm "$folder/mine.txt"
rmdir "$folder"
[ ! -e "$shortcut" ]

sensitive > "$work/after"; installed > "$work/apps-after"; traces > "$work/traces-after"
diff "$work/before" "$work/after"
diff "$work/apps-before" "$work/apps-after"
diff "$work/traces-before" "$work/traces-after"
echo "installed, updated and removed without a trace"

# Folders, drives and Win+E in Maia: what is written for it, and that all of it goes away again.
classes='HKCU\Software\Classes'
explorer="$classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}"
new_window="$explorer\\shell\\opennewwindow"
program=$(cygpath -w "$folder")\\maia.exe

# What the value without a name of the key $1 holds.
holds() { reg query "$1" /ve | tr -d '\r' | sed -n 's/^.*    REG_[A-Z_]*    //p'; }

# Puts a program in the place of Maia that only writes down how it was started.
stand_in() {
  rm "$folder/maia.exe"
  OUT=$program NOTE=$(cygpath -w "$work/asked") powershell -NoProfile -Command '
    $code = "class P { static void Main() { System.IO.File.WriteAllText(@`"" + $env:NOTE + "`", System.Environment.CommandLine); } }"
    Add-Type -TypeDefinition $code -OutputAssembly $env:OUT -OutputType WindowsApplication'
  [ -f "$folder/maia.exe" ]
}

# Has Windows open $1 as another program would, by the verb $2 or that of a double click, and says
# what the stand-in was started with; nothing when it was not. Waits $3 seconds at most.
asked() {
  rm -f "$work/asked"
  WHAT=$1 VERB=$2 powershell -NoProfile -Command '
    if ($env:VERB) { Start-Process $env:WHAT -Verb $env:VERB } else { Start-Process $env:WHAT }'
  for _ in $(seq "$3"); do [ ! -s "$work/asked" ] || break; sleep 1; done
  if [ -f "$work/asked" ]; then cat "$work/asked"; fi
}

# Fails unless $2, which is $1, is $3.
same() { [ "$2" = "$3" ] || { printf '%s is "%s" and not "%s"\n' "$1" "$2" "$3" >&2; exit 1; }; }

is_on() {
  for kind in Directory Drive; do
    same "the command of $kind" "$(holds "$classes\\$kind\\shell\\open\\command")" "\"$program\" \"%1\""
    same "the verb of $kind" "$(holds "$classes\\$kind\\shell")" open
  done
  same "the command of Win+E" "$(holds "$new_window\\command")" "\"$program\""
}

# Compares with before; $1 says what was done.
is_as_before() {
  sensitive > "$work/now"
  diff "$work/before" "$work/now" || { echo "$1 left something" >&2; exit 1; }
  if reg query 'HKCU\Software\io.github.yappologistic.Maia' > "$work/kept" 2>&1; then
    echo "$1 left what was kept" >&2; exit 1
  fi
}

# What decides now what opens folders.
openers() {
  for key in "$classes\\Directory" "$classes\\Drive" "$explorer"; do keys "$key" /s; done
}

# Fails when anything of this person still starts Maia. Windows itself notes the names of programs that
# it has shown, below "Local Settings", and starts nothing by them.
no_command_left() {
  if keys "$classes" /s | grep -vF 'Software\Classes\Local Settings' | grep -iF "$program"; then
    echo "a command of Maia is left" >&2; exit 1
  fi
}

# Turns it on and gives everything back, by Maia and by the uninstaller. What is there now, which is
# $1, has to be there again.
comes_back() {
  openers > "$work/theirs"
  for way in maia uninstaller; do
    "$setup" /S
    "$folder/maia.exe" --set-default
    is_on
    if [ "$way" = maia ]; then
      "$folder/maia.exe" --unset-default
      openers | diff "$work/theirs" - || { echo "$way lost $1" >&2; exit 1; }
    fi
    uninstall "$folder/uninstall.exe"
    openers | diff "$work/theirs" - || { echo "$way lost $1" >&2; exit 1; }
  done
}

# Takes away what was tried with the verb for Win+E, and the key above it when that came with it.
no_explorer() {
  reg delete "$explorer" /f
  if ! grep -qx 'HKEY_CURRENT_USER\\Software\\Classes\\CLSID' "$work/before" \
    && [ -z "$(reg query "$classes\\CLSID" | tr -d '\r\n')" ]; then
    reg delete "$classes\\CLSID" /f
  fi
}

# Takes away the verbs that were tried for folders and drives, and the keys above them when those came with
# them: other programs have entries of their own beside the verbs.
no_verbs() {
  local kind
  for kind in Directory Drive; do
    if reg query "$classes\\$kind\\shell" > /dev/null 2>&1; then
      reg delete "$classes\\$kind\\shell" /f
    fi
    if ! grep -qx "HKEY_CURRENT_USER\\\\Software\\\\Classes\\\\$kind" "$work/before" \
      && [ -z "$(reg query "$classes\\$kind" 2> /dev/null | tr -d '\r\n')" ]; then
      reg delete "$classes\\$kind" /f 2> /dev/null || true
    fi
  done
}

# Has Windows refuse to read the key $1 of this person, when $2 is "deny", or allows it again.
refuse() {
  WHICH=$1 HOW=$2 powershell -NoProfile -Command '
    $ErrorActionPreference = "Stop"
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($env:WHICH, "ReadWriteSubTree", "ReadPermissions, ChangePermissions")
    $me = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $rule = New-Object Security.AccessControl.RegistryAccessRule($me, "QueryValues", "Deny")
    $access = $key.GetAccessControl("Access")
    if ($env:HOW -eq "deny") { $access.AddAccessRule($rule) } else { [void] $access.RemoveAccessRule($rule) }
    $key.SetAccessControl($access)'
}

# Fails unless a program that asks Windows to show a.txt in the folder $1 is told soon that it is done.
# Without a window that Windows finds it would wait for 20 seconds. $2 says how it was tried.
answered() {
  WHERE=$1 timeout 60 powershell -NoProfile -Command '
    $ErrorActionPreference = "Stop"
    Add-Type -Namespace Try -Name Folders -MemberDefinition @"
      [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
      public static extern int SHParseDisplayName(string name, IntPtr with, out IntPtr item, uint ask, IntPtr answer);
      [DllImport("shell32.dll")]
      public static extern int SHOpenFolderAndSelectItems(IntPtr folder, uint count, IntPtr[] items, uint flags);
"@
    $folder = $file = [IntPtr]::Zero
    [void] [Try.Folders]::SHParseDisplayName($env:WHERE, 0, [ref] $folder, 0, 0)
    [void] [Try.Folders]::SHParseDisplayName("$env:WHERE\a.txt", 0, [ref] $file, 0, 0)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $answer = [Try.Folders]::SHOpenFolderAndSelectItems($folder, 1, @($file), 0)
    "answer {0:x} after {1} ms" -f $answer, $clock.ElapsedMilliseconds
    if ($answer -ne 0 -or $clock.ElapsedMilliseconds -gt 10000) { exit 1 }' \
    || { echo "a file was not shown $2" >&2; exit 1; }
}

# A program that is not the installed one cannot do it.
"$setup" /S
cp "$folder/maia.exe" "$other/maia.exe"
if "$other/maia.exe" --set-default; then echo "a copy took the folders" >&2; exit 1; fi
is_as_before "a copy"

"$folder/maia.exe" --set-default
is_on
"$folder/maia.exe" --set-default
is_on
# Over itself, as an update does, the choice stays.
"$setup" /S
is_on
"$folder/maia.exe" --unset-default
is_as_before "turning it off"
# Any Maia turns it off, also when the installed one has lost its uninstaller.
"$folder/maia.exe" --set-default
rm "$folder/uninstall.exe"
"$other/maia.exe" --unset-default
is_as_before "turning it off with a copy"
"$setup" /S

# The top of a drive arrives whole: Windows gives it as "C:\", which programs read as C:".
printf '@"%s" --which "C:\\"\r\n' "$program" > "$work/top.cmd"
cmd /c "$(cygpath -w "$work/top.cmd")" | tr -d '\r' > "$work/top"
head -n 1 "$work/top" | grep -qxF 'C:\' || { cat "$work/top" >&2; exit 1; }

# A program that wants a file shown in its folder, as browsers do for a download, is answered at once
# while folders open in Maia: when Maia is closed, when it is open, and with the folder open already.
"$folder/maia.exe" --set-default
for name in closed open open; do
  mkdir -p "$work/shown $name"
  echo one > "$work/shown $name/a.txt"
  answered "$(cygpath -lw "$work/shown $name")" "with Maia $name"
done
taskkill /F /IM maia.exe

# What Windows does with it: folders and drives open in Maia, and the Recycle Bin does not.
stand_in
mkdir "$work/a b"
# With its long name, as the shell gives it on.
place=$(cygpath -lw "$work/a b")
for verb in '' open; do
  same "what a folder starts" "$(asked "$place" "$verb" 30)" "\"$program\" \"$place\""
  same "what a drive starts" "$(asked 'C:\' "$verb" 30)" "\"$program\" \"C:\\\""
done
same "what the Recycle Bin starts" "$(asked 'shell:RecycleBinFolder' '' 8)" ""
same "what the Control Panel starts" "$(asked 'shell:ControlPanelFolder' '' 8)" ""
# Not every computer without a person at it has a desktop that takes keys, so this only tells.
rm -f "$work/asked"
powershell -NoProfile -Command '
  Add-Type -Namespace Try -Name Keys -MemberDefinition "[DllImport(`"user32.dll`")] public static extern void keybd_event(byte key, byte scan, int flags, System.IntPtr more);"
  foreach ($key in @(0x5B, 0), @(0x45, 0), @(0x45, 2), @(0x5B, 2)) { [Try.Keys]::keybd_event($key[0], 0, $key[1], [IntPtr]::Zero) }'
for _ in $(seq 10); do [ ! -s "$work/asked" ] || break; sleep 1; done
if [ -s "$work/asked" ]; then echo "Win+E started: $(cat "$work/asked")"; else echo "Win+E started nothing of Maia"; fi

# Uninstalled while it is on, by an uninstaller that has no Maia which starts.
echo broken > "$folder/maia.exe"
uninstall "$folder/uninstall.exe"
is_as_before "the uninstaller"

# A list of verbs, of which Windows takes the first that is there, comes back.
reg add "$classes\\Directory\\shell" /ve /d 'theirs,open' /f
reg add "$classes\\Directory\\shell\\theirs\\command" /ve /d 'theirs.exe "%1"' /f
reg add "$classes\\Drive\\shell" /ve /d 'missing theirs' /f
reg add "$classes\\Drive\\shell\\theirs\\command" /ve /d 'theirs.exe "%1"' /f
comes_back "a list of verbs"
no_verbs

# What a double click did before is not named any more when its program was removed meanwhile, also
# when that left its verb there.
printf 'x' > "$work/gone.exe"
reg add "$classes\\Directory\\shell" /ve /d 'theirs,open' /f
reg add "$classes\\Directory\\shell\\theirs\\command" /ve /d "\"$(cygpath -w "$work/gone.exe")\" \"%1\"" /f
comes_back "a program that is there"
rm "$work/gone.exe"
for way in maia uninstaller; do
  reg add "$classes\\Directory\\shell" /ve /d 'theirs,open' /f
  "$setup" /S
  "$folder/maia.exe" --set-default
  if [ "$way" = maia ]; then "$folder/maia.exe" --unset-default; fi
  uninstall "$folder/uninstall.exe"
  if holds "$classes\\Directory\\shell" | grep theirs; then
    echo "a double click runs a program that is gone, after $way" >&2; exit 1
  fi
done
no_verbs

# A program of 64 bits in System32 is there, though the uninstaller has 32 and would see another one.
[ -f "$SYSTEMROOT/System32/smss.exe" ]
[ ! -f "$SYSTEMROOT/SysWOW64/smss.exe" ]
reg add "$classes\\Directory\\shell" /ve /d open /f
reg add "$classes\\Directory\\shell\\open\\command" /ve /d "\"$SYSTEMROOT\\System32\\smss.exe\" \"%1\"" /f
comes_back "a program in System32"
no_verbs

# What stands beside the verb for Win+E is not Maia's to take away.
for verb in none opennewwindow; do
  reg add "$explorer\\shell" /ve /d "$verb" /f
  comes_back "the verb of Explorer"
done
no_explorer

# What was there before comes back with the kind that it had, and what came after Maia stays.
reg add "$classes\\Directory\\shell\\open\\command" /ve /t REG_EXPAND_SZ /d 'theirs.exe "%1"' /f
reg add "$classes\\Directory\\shell\\open" /v Icon /t REG_BINARY /d 0102 /f
reg add "$classes\\Directory\\shell\\open\\ddeexec" /ve /d '[theirs]' /f
reg add "$classes\\Directory\\shell\\open\\ddeexec\\topic" /v 'a name' /t REG_MULTI_SZ /d 'one\0two' /f
reg add "$classes\\Directory\\shell\\Other\\command" /ve /d 'other.exe "%1"' /f
reg add "$new_window" /v Icon /t REG_DWORD /d 5 /f
reg add "$new_window\\command" /ve /d theirs.exe /f
comes_back "a verb of the same name"

# When what was kept cannot be copied back, or nobody can see whose command is there, Maia stays, and
# so does what was kept.
kept='Software\io.github.yappologistic.Maia\Directory\Before\open\ddeexec'
for unread in "$kept" 'Software\Classes\Directory\shell\open\command'; do
  "$setup" /S
  "$folder/maia.exe" --set-default
  refuse "$unread" deny
  # In its place, not from a copy, so that its answer can be seen.
  answer=0
  "$folder/uninstall.exe" /S "_?=$(cygpath -w "$folder")" || answer=$?
  refuse "$unread" allow
  same "the answer of an uninstaller that cannot read $unread" "$answer" 2
  [ -f "$folder/maia.exe" ]
  same "what was kept" "$(holds "HKCU\\$kept")" "[theirs]"
  uninstall "$folder/uninstall.exe"
  openers | diff "$work/theirs" -
done

# While one program changes it, no other does, and waiting for it ends.
"$setup" /S
rm -f "$work/alone"
WHERE=$(cygpath -w "$work/alone") powershell -NoProfile -Command '
  $one = New-Object Threading.Mutex($false, "Local\io.github.yappologistic.Maia.folders")
  [void] $one.WaitOne(); [void] (New-Item $env:WHERE); while (Test-Path $env:WHERE) { Start-Sleep 1 }' &
holder=$!
for _ in $(seq 60); do [ ! -f "$work/alone" ] || break; sleep 1; done
answer=0
"$folder/maia.exe" --set-default || answer=$?
[ "$answer" -ne 0 ]
openers | diff "$work/theirs" -
answer=0
"$folder/uninstall.exe" /S "_?=$(cygpath -w "$folder")" || answer=$?
same "the answer of an uninstaller that has to wait" "$answer" 2
[ -f "$folder/maia.exe" ]
rm "$work/alone"
wait "$holder"
"$folder/maia.exe" --set-default
is_on
uninstall "$folder/uninstall.exe"
openers | diff "$work/theirs" -

# It is Maia's as well where the folder of the programs has moved since it was turned on.
"$setup" /S
"$folder/maia.exe" --set-default
moved='C:\Moved\Maia\maia.exe'
for kind in Directory Drive; do
  reg add "$classes\\$kind\\shell\\open\\command" /ve /d "\"$moved\" \"%1\"" /f
done
reg add "$new_window\\command" /ve /d "\"$moved\"" /f
uninstall "$folder/uninstall.exe"
openers | diff "$work/theirs" -

# Cut off while it copied that back, the next run starts it again.
"$setup" /S
"$folder/maia.exe" --set-default
reg delete "$classes\\Directory\\shell\\open" /f
reg add "$classes\\Directory\\shell" /ve /d none /f
reg add "$classes\\Directory\\shell\\Maia.new" /v Icon /d half /f
uninstall "$folder/uninstall.exe"
openers | diff "$work/theirs" -

"$setup" /S
"$folder/maia.exe" --set-default
reg add "$classes\\Directory\\shell\\open\\command" /ve /d 'later.exe "%1"' /f
keys "$classes\\Directory" /s > "$work/theirs"
uninstall "$folder/uninstall.exe"
keys "$classes\\Directory" /s > "$work/theirs-now"
diff "$work/theirs" "$work/theirs-now"
no_command_left
no_verbs
no_explorer
is_as_before "the uninstaller, beside another program,"

# By hand, as docs/platforms.md says it, when Maia and its uninstaller are gone.
"$setup" /S
"$folder/maia.exe" --set-default
awk '/^```powershell$/ { on = 1; next } /^```$/ { on = 0 } on' "$root/docs/platforms.md" > "$work/by-hand.ps1"
[ -s "$work/by-hand.ps1" ]
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$work/by-hand.ps1")"
no_command_left
for kind in Directory Drive; do
  if reg query "$classes\\$kind\\shell" /ve 2> /dev/null | grep -q open; then
    echo "a double click on a $kind names a verb that is gone" >&2; exit 1
  fi
done
uninstall "$folder/uninstall.exe"
is_as_before "the command by hand"
# What another program has put there since stays, and what is Maia's beside it goes.
"$setup" /S
"$folder/maia.exe" --set-default
reg add "$classes\\Directory\\shell\\open\\command" /ve /d 'later.exe "%1"' /f
reg add "$classes\\Drive\\shell" /ve /d 'later open' /f
reg add "$classes\\Drive\\shell\\later\\command" /ve /d 'later.exe "%1"' /f
keys "$classes\\Directory" /s > "$work/theirs"
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$work/by-hand.ps1")"
keys "$classes\\Directory" /s | diff "$work/theirs" -
same "a double click on a drive" "$(holds "$classes\\Drive\\shell")" 'later open'
same "the command of another program" "$(holds "$classes\\Drive\\shell\\later\\command")" 'later.exe "%1"'
no_command_left
uninstall "$folder/uninstall.exe"
no_verbs
is_as_before "the command by hand, beside another program,"
traces > "$work/traces-after"
diff "$work/traces-before" "$work/traces-after"
rm -rf "$work"
echo "folders opened in Maia and were given back"
