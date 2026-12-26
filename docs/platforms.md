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

ARM computers with Windows take the `aarch64` files. The `.zip` writes nothing to the registry.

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
