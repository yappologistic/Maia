# Linux, Windows and macOS

Maia is the same program on each: the same window, keys, views, previews, git and jobs. This page says
what it does to a computer, where it keeps its things, and what differs.

## What it changes on your computer

A file manager has your files in its hands. These rules hold everywhere, and tests hold them.

- **It runs as you.** No service, no driver, nothing that starts with the computer. Maia never asks for an
  administrator, but for the retry on Linux that you choose yourself.
- **It puts itself nowhere but its folder.** It registers no file types, adds nothing to Explorer or Finder,
  and leaves `PATH` and the default programs alone. On Linux it opens folders for other programs once you
  turn that on, and gives back what was there before.
- **Deleting is the system's Recycle Bin or Trash.** Where a file cannot go there, on a network share for
  example, Maia says so and leaves it where it is. Deleting for good is a command of its own that asks.
- **The system's own folders are not touched**: Maia refuses to delete, move or rename them, the top of a
  drive, and your home folder itself.
- **Links are not followed** when it deletes: what a link, a junction or a mount leads to stays.
- **What came from the internet stays marked** as such, so that Windows and macOS ask before it is started.

## Installing and removing

| | Windows 10 (1809) and 11 | macOS 13 and newer | Linux |
| --- | --- | --- | --- |
| Get | `Maia-VERSION-windows-x86_64-setup.exe`, or the `.zip` to run from any folder | `Maia-VERSION-macos.dmg` for Apple and Intel processors | packages, an AppImage or one file, see the [README](../README.md#install) |
| It goes to | `%LOCALAPPDATA%\Programs\Maia` | where you drag it, usually Applications | see the README |
| It writes besides | a shortcut in the start menu, and one entry for “Installed apps”: `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia` | nothing | see the README |
| Remove it | Settings > Apps, or `uninstall.exe` in its folder | drag it to the Trash | your package manager, or `maia --uninstall` |

On Linux a package manager leaves the files in a home folder alone. So where Maia was the default file
manager, they are written such that the one before it opens folders again as soon as Maia is gone.

ARM computers with Windows take the `aarch64` files. The `.zip` writes nothing to the registry.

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
the registry, services, tasks and environment have to be the same afterwards as they were before
(`tools/try-setup.sh`). The disk image is opened and started on a real Mac (`tools/try-dmg.sh`).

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
| Looking into the trash, putting back any item, emptying it | the Recycle Bin of Windows opens | the Trash of macOS opens | in Maia |
| Undo of deleting | yes | yes | yes |
| Owner and permissions of a file | no | yes | yes |
| Trying again as the administrator | no | no | yes |
| Drives that are not mounted, and locked ones | Windows mounts and unlocks them | macOS mounts and unlocks them | mounted and unlocked in Maia |
| Shares, phones and cameras | those Windows shows as drives or paths | those macOS has mounted | opened by Maia |
| Erasing a disk, previous versions from snapshots | no | no | yes |
| Choosing which program always opens a kind of file | in the settings of Windows | in Finder | in Maia |
| Opening folders for other programs | no | no | when you turn it on |
| Updating itself | it shows where the new version is | it shows where the new version is | yes |

On Windows a folder that another program renames while Maia shows it goes on being shown under its old name until you
do something in it or refresh, unless the folder above it is on screen too, as in the tree and the columns: Windows
says nothing of it. And while Maia shows a folder, other programs cannot rename or move one that it is in. Maia itself
can.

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
