# Linux, Windows and macOS

Maia is the same program on each: the same window, keys, views, previews, git and jobs. This page says
what it does to a computer, where it keeps its things, and what differs.

## What it changes on your computer

A file manager has your files in its hands. These rules hold everywhere, and tests hold them.

- **It runs as you.** No service, no driver, nothing that starts with the computer. Maia never asks for an
  administrator, but for trying again what was refused, on Linux and Windows, and for *Run as Administrator* in the
  menu of a program on Windows, when you choose that yourself. Even then Maia does not get the rights: the system
  asks you, and does that one thing.
- **It puts itself nowhere but its folder.** It registers no file types, adds nothing to Explorer or Finder,
  and leaves `PATH` and the default programs alone. The one exception is macOS, where *Open With* lists Maia for
  folders. It opens folders for other programs once you turn that on, and gives back what was there before. What
  that means [on Windows](#folders-in-maia-on-windows) and [on macOS](#folders-in-maia-on-macos) is below.
- **Deleting is the system's Recycle Bin or Trash.** Where a file cannot go there, on a network share for
  example, Maia says so and leaves it where it is. Deleting for good is a command of its own that asks.
- **The system's own folders are not touched**: Maia refuses to delete, move or rename them, the top of a
  drive, and your home folder itself.
- **Links are not followed** when it deletes: what a link, a junction or a mount leads to stays.
- **What came from the internet stays marked** as such, so that Windows and macOS ask before it is started.

## Installing and removing

| | Windows 10 (1809) and 11 | macOS 13 and newer | Linux |
| --- | --- | --- | --- |
| Get | `Maia-VERSION-windows-x86_64-setup.exe`, or the `.zip` to run from any folder | `Maia-VERSION-macos-universal.dmg`, one file for Apple silicon and Intel | packages, an AppImage or one file, see the [README](../README.md#install) |
| It goes to | `%LOCALAPPDATA%\Programs\Maia` | where you drag it, usually Applications | see the README |
| It writes besides | a shortcut in the start menu, and one entry for “Installed apps”: `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia` | nothing | see the README |
| Remove it | Settings > Apps, or `uninstall.exe` in its folder | drag it to the Trash | your package manager, or `maia --uninstall` |

On Linux a package manager leaves the files in a home folder alone. So where Maia was the default file
manager, they are written such that the one before it opens folders again as soon as Maia is gone; files
of Maia 0.8.0 are, once a newer one was started. Where Maia opened and saved files for other programs,
the first such dialog after that fails, and the next ones come from the program before it.

ARM computers with Windows take the `aarch64` files. The `.zip` writes nothing to the registry, and cannot have
[folders open in Maia](#folders-in-maia-on-windows).

The Windows installer writes to that one folder only, whatever its command line says, and leaves another
program called Maia alone. With `/S` it asks nothing and says how it went with its exit code:

| Code | What it means |
| --- | --- |
| 0 | Maia is installed. |
| 2 | Maia is open, or a file could not be written. A Maia that was there still works: close it and try again. |
| 3 | This Windows is too old, or has 32 bits. |
| 4 | Something that is not from this installer has the place. Nothing was changed. |

Neither program is signed with a paid certificate, so both systems ask at the first start:

- **Windows** says that it protected your PC. Choose *More info*, then *Run anyway*. The checksums of the
  release are in `SHA256SUMS`: `certutil -hashfile FILE SHA256` says whether yours is the same.
- **macOS** says that Apple could not check it. Open System Settings > Privacy & Security and choose *Open
  Anyway*. macOS also asks before Maia may read the desktop, documents, downloads or a drive.

Before every release the installer is run on a real Windows: it is installed, updated and removed there, and
the registry, services, tasks and environment have to be the same afterwards as they were before, also when
folders opened in Maia meanwhile (`tools/try-setup.sh`). The disk image is opened and started on a real Mac of each kind, with Apple silicon and with Intel (`tools/try-dmg.sh`).

## Folders in Maia on Windows

Off until you turn it on, in Options > System > *Open folders in Maia* or with `maia --set-default`. Then
folders and drives that other programs open, a double click on one in Explorer or on the desktop, and the keys
Win+E open in Maia. So do files that a program wants shown in their folder, as a browser does for a
download: Maia opens the folder and chooses them. `maia --unset-default` or the same switch gives them back, and so does removing Maia.

Explorer is still there, and nothing of it is replaced or stopped:

- *Show in Explorer* in Maia's menus shows a file or folder there. So does Win+R with `explorer`.
- What has no path stays in Explorer: This PC, the Control Panel, the Recycle Bin, phones, libraries. So do the
  tree and the address bar of its windows, and *Open in new window*.
- Some programs start `explorer /select` themselves to show a file. That is Explorer by name, and it stays so.
- Win+E itself, on newer versions of Windows 11 (seen on 26H2, build 26300): they open Explorer without asking who
  has the key. Only a program that runs all the time and listens to every key could change that, and Maia does not.
- The File Explorer button of the taskbar may open Maia too: some versions of Windows have it do what Win+E does.

For the files, a Maia that runs tells Windows which folders it shows, in the list where Explorer has its
windows too (`IShellWindows`). Nothing of it is written down. It is there while the option is on and Maia has a
window, and Windows takes it out when Maia ends in any way. Programs that go through that list find these
folders by name, the desktop and the downloads more than once, for Windows has several places for them. They
cannot close or steer Maia there. The program that asks waits until Maia has taken the
files, which is a moment. Should the whole of Maia be frozen, it waits as long as that lasts, as it would for a
frozen Explorer.

It is written for you alone, without an administrator, in `HKCU\Software\Classes`:

| Key | What Maia sets |
| --- | --- |
| `Directory\shell` and `Drive\shell` | the verb for a double click, `open` |
| `Directory\shell\open\command` and `Drive\shell\open\command` | `"…\Maia\maia.exe" "%1"`, and an empty `DelegateExecute` |
| `CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` | `"…\Maia\maia.exe"` for Win+E, and the same |

The kind `Folder` would take in what has no path as well, so Maia leaves it alone. What stood in these places
before is copied to `HKCU\Software\io.github.yappologistic.Maia` first and goes back from there, with the kind of
each value and with what was not there gone again. Two things do not go back: what another program has put
there since, which is that program's, and whatever would start a program that is no longer on the disk.

Only the Maia of the installer can turn it on, since its uninstaller gives folders back also when `maia.exe`
does not start or is gone. Any Maia can turn it off, also the one from the `.zip`. Windows has
nothing to fall back to: should a virus scanner or somebody take `maia.exe` away, folders do not open by a
double click until one of these is done.

- Remove Maia in Settings > Apps, or run `%LOCALAPPDATA%\Programs\Maia\uninstall.exe`.
- Or install it again.
- Or unpack the `.zip` anywhere, open a terminal in that folder and run `.\maia.exe --unset-default`.
- Or, when the whole folder is gone, open PowerShell from the start menu and run this one line. It takes away
  only what still starts Maia, and Windows then opens folders the way it came:

```powershell
'Directory\shell\open', 'Drive\shell\open', 'CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow' | ForEach-Object { $verb = "HKCU\Software\Classes\$_"; $shell = $verb -replace '\\[^\\]*$'; if ((reg query "$verb\command" /ve) -match '\\maia\.exe"') { if ((reg query $shell /ve) -match '_SZ\s+open$') { reg delete $shell /ve /f }; reg delete $verb /f } }
```

Turn it off before you install a Maia older than 0.8.1 over this one: the uninstaller of those knows nothing of it.

## Folders in Maia on macOS

Off until you turn it on, in Options > System > *Open folders in Maia* or with
`/Applications/Maia.app/Contents/MacOS/maia --set-default`. macOS has two settings for it, and lets a program have
them to a different degree:

| | macOS 13 to 15 | macOS 26 |
| --- | --- | --- |
| *Show in Finder* of other programs, and `open -R`: Maia opens the folder and chooses the files | yes | yes |
| Folders that other programs open, and `open` in a terminal | yes | no, macOS refuses it to every program and opens Finder |
| Dropping a folder on Maia's icon in the Dock, and *Open With* in Finder | always | always |

The same switch or `--unset-default` gives them back. Finder is still there, and nothing of it is replaced or
stopped: the desktop, its own windows and its icon in the Dock work as before. A few programs ask Finder by its
name to show a file, and that stays so.

macOS does not say whether a program wants a folder opened or shown. Maia opens it then, and chooses only files
and what macOS shows as one thing, such as an application.

It is written for you alone, without an administrator:

- `NSFileViewer` among the settings for all programs (`defaults read -g NSFileViewer`) names the application that
  shows files. Without it that is Finder.
- Launch Services has the application for the kind `public.folder`.

What was there before is kept in `finder.json` beside Maia's other data until it goes back. What another program
has put there since stays, and an application that is no longer there is not named again: Finder is.

One thing is left on macOS 13 to 15: Launch Services has no way to forget a choice, so after the switch was on it names
Finder for folders where it named nobody before. Folders open in Finder either way.

Maia has to be in the Applications folder, or another that it stays in, to turn it on. When you put Maia in the
Trash without turning it off, macOS uses Finder again by itself. To take the settings away by hand, put Maia in the
Trash and run `defaults delete -g NSFileViewer` in Terminal.

## Where its files are

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Settings | `%APPDATA%\Maia` | `~/Library/Application Support/Maia` | `~/.config/maia` |
| Bookmarks, tags, layouts | `%LOCALAPPDATA%\Maia\Data` | `~/Library/Application Support/Maia/Data` | `~/.local/share/maia` |
| Last window, undo, crash log | `%LOCALAPPDATA%\Maia\State` | `~/Library/Application Support/Maia/State` | `~/.local/state/maia` |
| What can be made again | `%LOCALAPPDATA%\Maia\Cache` | `~/Library/Caches/Maia` | `~/.cache/maia` |

They stay when Maia is removed. Delete the folders to be rid of them. [files.md](files.md) says what each
file is.

## What differs

Where Linux has `Ctrl`, a Mac has Command; Control in the terminal stays Control. What cannot be done
well on a system is not on screen there:

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Programs that open files from strangers are kept from the network and from changing your files | no, so Maia does not start them | yes | yes, from Linux 5.19 on; before that only from the network |
| Films and music beside the list | no, for that reason; Enter opens them in your player | with ffmpeg | with ffmpeg |
| Looking into the trash, putting back any item, emptying it | in Maia, for the bins of all your drives together | the Trash of macOS opens | in Maia |
| Undo of deleting | yes | yes | yes |
| Owner and permissions of a file | in the dialog of Windows, which *Properties of Windows* opens | yes | yes |
| Keys | F5 reads the folder again and F6 goes to the next panel; copying and moving to the other panel have Alt+F5 and Alt+F6 | Command instead of Ctrl; F5 and F6 copy and move to the other panel | F5 and F6 copy and move to the other panel |
| Trying again as the administrator | yes, where Windows asks for one | no | yes |
| Drives that are not mounted, and locked ones | Windows mounts and unlocks them | macOS mounts and unlocks them | mounted and unlocked in Maia |
| Shares, phones and cameras | those Windows shows as drives or paths | those macOS has mounted | opened by Maia |
| Erasing a disk, previous versions from snapshots | no | no | yes |
| Choosing which program always opens a kind of file | in the settings of Windows | in Finder | in Maia |
| Opening folders for other programs | when you turn it on | when you turn it on; from macOS 26 on only the files that other programs show in Finder | when you turn it on |
| A window that lets something through | Mica, Mica Alt and Acrylic, on Windows 11 from 22H2 on | no | blurred, on a Wayland desktop that can do it |
| Icons, fonts and signs on buttons as the system has them | yes, switched on in Options > Appearance | with the *macOS style* | icons, from the theme of the desktop |
| The whole window in the manner of the system | *Windows style* in Options > Appearance, which chooses the row above, Mica and a theme in your accent colour | *macOS style* in Options > Appearance, with glass, and a theme in your accent colour | no |
| Updating itself | yes, when the installer put it there; else it shows where the new version is | yes, in a folder you may write to, such as Applications; else it shows where the new version is | yes |

The window is solid until something else is chosen in Options > Appearance > *Window background*. Lists, menus and
dialogs stay solid then too. The system can refuse: an older Windows, a computer without a graphics card, a remote
session, a battery that is being saved, high contrast, or *Transparency effects* turned off in the settings of Windows. The
window then looks as if nothing had been chosen. Windows does the same to a window without the keyboard.

The icons, fonts and signs of Windows are used where they are installed, and never come with Maia. An icon is asked
for by the end of a name, so Windows never looks into the file. Only a program and a shortcut have their own, and only on
a disk of this computer: a shortcut that names an icon on another computer gets a plain one, or opening a folder would
sign the person in there. A sign that the fonts of Windows do not have stays Maia's. Which folders are Documents,
Pictures and the like, and their icons, comes from the list Windows keeps of them; the folders are not looked at.

The *macOS style* begins as Finder does where you have not chosen otherwise: folders stand among the files, their sizes
are not added up, the disk of the system goes by its name, the sidebar is as narrow, and kinds of files have the words of
macOS, in a list mostly as short as in Finder. A few are told by the ending alone and differ there, such as `.pem`. Return
gives a name and Command with the arrow down opens. Command with 1 to 4 shows icons, the list, columns or the stack; those keys are
for the first four tabs otherwise. Space or Command+Y shows the chosen file large over the window (Quick Look), and the
arrows go on to the next one. Command+I shows information, Command+Option+I the preview beside the list, Command+D
duplicates and Command+Shift+D bookmarks a folder. The sidebar has the places in the order of Finder. Keys that you chose
yourself stay. What you choose with the style on is kept apart, so
without it Maia looks as it did before. On macOS 26 the window then also gets an empty toolbar of the system, which shows
nothing: macOS rounds a window more that has one. A window that fills the screen has none, and moves down below the menus and
the title bar of macOS while those are there.

The icons and fonts of macOS and its signs on buttons (SF Symbols) are Apple's and never come with Maia either. With
*macOS style* on, macOS draws them while Maia runs. They are kept in memory only, and none of them is written to the
disk. macOS is asked by the ending of a name, so it does not open the file. Only for the first page of a text, which
stands for its icon where that is larger than in a row, does Quick Look read the file. That page is kept in the
cache of small pictures, as the first page of a PDF is. A folder
with something in it shows that as in Finder: Maia looks whether there is anything, but not in the desktop, documents,
downloads, the Library and other drives, where macOS would ask you, nor in a folder whose content is only in iCloud. Some
folders are asked for by their place: applications, the folders of macOS itself such as Library, and those that were given
an icon or a colour in the Finder. A sign that your macOS does not have stays Maia's.

Maia updates itself on Windows when you ask for it in Options. It gets the setup of the release from the page on GitHub,
compares it with every checksum there, and asks about unsaved work and jobs as on quitting. Then it closes, and a copy of
it that is left behind runs the setup and starts Maia, which says how it went. If the setup fails or the new Maia does not
start, the old one stays or comes back, in “Installed apps” too. What this takes is in `%LOCALAPPDATA%\Maia` until then.

On macOS it is you who asks for it too. Maia gets the disk image of the release, compares it with every checksum there,
opens it without showing it, and copies the application into the folder `.maia-update` beside Maia.app. There it has to be
Maia of that version, for Apple silicon and Intel, with its signature whole, and it has to start once. When Maia closes,
both change places in one step, so there is a whole Maia.app at any moment, also when the power fails. The old one goes
once the window of the new one is there; if it does not come, the old one is put back and says so. What an update leaves
that was cut off is taken away at the next start. Nothing is changed while Maia runs from the disk image, in a folder you
may not write to, or from Homebrew: the page of the release opens then. Maia is not signed with a paid certificate, so
macOS takes every version for another program and may ask again whether it may open your desktop, documents and downloads.

As the administrator, Windows copies, moves, renames, makes or deletes with its own file operation, after its own question.
Nothing is written over: what would take a name that is used gets another. The dialog *Properties of Windows* runs in a
process of its own, since other programs add to it and could take Maia down with them.

On Windows a folder that another program renames while Maia shows it goes on being shown under its old name until you
do something in it or refresh, unless the folder above it is on screen too, as in the tree and the columns: Windows
says nothing of it. And while Maia shows a folder, other programs cannot rename or move one that it is in. Maia itself
can.

On Windows the Recycle Bin in Maia shows what you threw away on every drive of this computer, whichever program did
it, under the names things had. Nobody else's is read, nor one on another computer. A disk that has no letter and is
seen only in a folder is left out, and so is a thing without a readable note of where it was. What is in there can
be looked at, put back or deleted for good; to open or copy something, put it back first. Something goes back to the
drive it is on, also when that has another letter by now, and never in the place of something else without asking.
*Show in Explorer* opens the Recycle Bin of Windows.

On Windows Maia reads and writes zip, tar and tar.gz by itself, so names in any script come out as they went in.
A tar.xz, tar.bz2 or tar.zst also takes the program for its compression or 7z, and 7z does its own archives, rar, iso images
and those with a password. Only what can be made is offered.

On Windows a repository whose settings or borrowed objects lead to another computer, such as a clone that
was made with `--shared` or `--reference` from a network share, has no marks, history or branches in
Maia. Git would sign in there with your name and password at the first look, and a repository from a
stranger could name any computer.

When Maia crashes or is killed while git changes something, what goes on depends on the system. On
Windows git and its hooks end too. On Linux git ends, and a hook that it had started goes on. On macOS
both go on. What was stopped part way is said beside the branch at the foot of the panel, and *Changes*
offers to go on with it or to stop it. Where git left a lock behind, *Changes* says how old it is and
shows where; Maia never deletes one, since another git may be at work.

Git, ffmpeg, ImageMagick and others are used when they are installed, on every system. Setup in Maia says which
are there.
