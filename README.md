# Maia

A fast, keyboard-first file manager for Linux, Windows and macOS, written in Rust with
[Rune](https://github.com/anomalyco/rune). One file of about 27 MB with split panels, tabs,
live filtering, previews, git and background file operations. It opens in about a tenth of a second and
stands still, drawing nothing, while nothing changes.

![A project's files beside its git history](docs/images/home.webp)

<p align="center">
  <a href="https://buymeacoffee.com/e_gurl">
    <img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Support Maia on Buy Me a Coffee" width="217" height="60">
  </a>
</p>

## What it does

- **Look at a folder your way**: a table, a tree, a compact list, columns, icons of any size, or a stack of
  cards to go through pictures with. Group, sort, or see every file below a folder at once.
- **Keep your hands on the keys**: go anywhere by a few letters, filter as you type, run every command from the
  palette, click anything by its letters. Every hotkey can be changed.
- **See inside without opening**: pictures, films, music, PDFs, code, Markdown, tables, databases, fonts, archives
  and logs beside the list. Text can be edited there.
- **Work in projects**: what git says beside each file, history, branches, changes to stage and commit, blame,
  search in the code, the project's tasks, and a terminal under the files that follows you.
- **Change files, and take it back**: copy and move in the background, rename many at once, archives with or without a
  password, converting, cropping and turning pictures, merging PDFs, music tags. Undo has a history.
- **Make room**: what fills the disk as a ring or a map, files you have twice, builds that can be made again, and a
  folder sorted into others.
- **Make it yours**: over a hundred themes, light or dark as the desktop is, layouts, bookmarks, marks, tags, smart
  folders and actions of your own.

Some of it differs from system to system: films and music do not play beside the list on Windows, for example, and
drives are formatted on Linux only. [docs/platforms.md](docs/platforms.md#what-differs) has the whole table.

![Six windows in the light theme: a project's tree, a picture, the palette, a menu, git changes and the space used](docs/images/windows.webp)

## New in 0.8

Maia is written anew. Every command of 0.7 is there, with its name and key, and your settings, bookmarks, tags and
layouts are read as they are.

- **Windows and macOS** besides Linux, each with an installer of its own.
- **Faster**: on one computer without a graphics card, the first picture came after 101 ms and not 283, the palette after
  57 ms and not 837, and a filtered list 15 ms after the key and not 556. It uses less memory, too. The program itself
  has grown, from 7 MB to 27.
- **A new look**, with the themes Day and Night, a deeper stack, and menus you can type in.
- **Safer**: a move to another disk is checked before the original goes, what is replaced goes to the trash, the system's own
  folders are refused, and programs that open a file for a preview are locked in where the system can do that.
- **Nothing in the way**: git history, changes and the README of a folder stand beside your files and not over them,
  and the space used is a page in a tab.

[docs/files.md](docs/files.md#coming-from-07-and-going-back) says how to go back to 0.7.

![The stack: the pictures of a folder as cards, one in front](docs/images/stack.webp)

## Install

The [latest release](https://github.com/yappologistic/Maia/releases/latest) has these, each for x86_64
and ARM64:

| | File | How |
|---|---|---|
| **Windows** 10 (1809), 11 | `Maia-VERSION-windows-x86_64-setup.exe` | run it: it installs for you alone, without an administrator |
| | `Maia-VERSION-windows-x86_64.zip` | unpack it anywhere and run `maia.exe` |
| **macOS** 13 and later | `Maia-VERSION-macos.dmg` | open it and drag Maia to Applications |
| **Debian**, Ubuntu, Mint, Pop!_OS | `maia_VERSION_amd64.deb` | `sudo apt install ./maia_*.deb` |
| **Fedora**, RHEL 10, openSUSE | `maia-VERSION-1.x86_64.rpm` | `sudo dnf install ./maia-*.rpm` |
| **Arch**, Manjaro, EndeavourOS | `maia-VERSION-1-x86_64.pkg.tar.zst` | `sudo pacman -U maia-*.pkg.tar.zst` |
| **Any Linux** | `Maia-VERSION-x86_64.AppImage` | make it executable and run it |
| | `maia-VERSION-linux-x86_64.tar.gz` | unpack and run `install.sh` (to `~/.local`, or `/usr/local` as root) |
| | `maia-linux-x86_64` | the program alone: run it with `--install` |

Maia is not signed with a paid certificate, so Windows and macOS ask before they start it the first time.
[docs/platforms.md](docs/platforms.md) says how to answer, what Maia writes to a computer, how it is
removed, and what differs between the systems. On Windows, folders of other programs open in Maia once you
turn that on, and as they did before when you turn it off or remove Maia.

Linux needs a Wayland or X11 desktop and glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and
later). Maia draws with Vulkan there, and by itself where there is none, such as in a virtual machine or
over a remote desktop.

To build it yourself you need [rustup](https://rustup.rs), which fetches the right Rust, and a C
linker (on Windows the Build Tools for Visual Studio, on macOS `xcode-select --install`):

```bash
git clone https://github.com/yappologistic/Maia.git
cd Maia
cargo build --release
```

### On Linux

`./target/release/maia --install` puts Maia in `~/.local/bin` and your app launcher, and `--uninstall` takes
it out again. To have other apps open folders in Maia, turn on
Options > System > Open folders in Maia, or run `maia --set-default`.

Maia can also be the Open and Save dialog of apps that ask the desktop portal for a
file: turn on Options > System > Open and Save for other programs, or run
`maia --set-picker` (`--unset-picker` gives it back). Chromium, Electron, Flatpak apps
and GTK 4.18 or later ask the portal by themselves; Firefox does with
`widget.use-xdg-desktop-portal.file-picker` set to 1 in `about:config`, GTK 3 apps with
`GTK_USE_PORTAL=1` and Qt apps with `QT_QPA_PLATFORMTHEME=xdgdesktopportal`.
xdg-desktop-portal older than 1.20.1 finds Maia only when it came from the .deb or .rpm.
The dialog's window class is `io.github.yappologistic.Maia.Picker`, for a window rule
that floats it.

### Programs it works with

Maia uses these when they are installed and works without them: `bsdtar` and `7z`
(archives), `ffmpeg` (video, sound, music tags), poppler (PDFs), LibreOffice (the
pages of Office documents, whose text is shown without it), ImageMagick (editing and converting pictures), `exiftool` (what cameras write into
pictures), `git`, `gh` (the GitHub page), `gio`, `sshfs`, `rclone`, `jmtpfs` and `gphotofs`
(servers, phones and cameras), `udisksctl` (drives), `pkexec` (administrator retries), `lp`
(printing), `sqlite3`, `ollama` (search by meaning) and your desktop's thumbnailers.

## Use

```bash
maia [PATH...]    # maia --help lists the options
```

Start typing to filter the folder you are in. The filter also takes conditions:
`size>100M`, `modified<7d` (and `created`, `accessed`), `tag:red`, `type:pictures`,
`ext:jpg,png`, `owner:root`, `*.rs`, `/^IMG_\d+/`, a `"quoted phrase"`. `a | b` (or
`OR`) is either, `-draft` (or `NOT`) leaves out, and parentheses group. Save as Smart
Folder keeps the whole filter in the sidebar. Every command is in the palette,
Ctrl+Shift+P, with its hotkey, and every hotkey can be changed there. Some to start
with:

| Action | Keys |
|---|---|
| Go to a place or path | Ctrl+P, Ctrl+L |
| A folder you use often, by a few letters | Ctrl+G |
| New tab, close tab, reopen | Ctrl+T, Ctrl+W, Ctrl+Shift+T |
| Split right, split below, switch panel | Ctrl+Shift+S, Ctrl+S, Tab |
| Preview, pictures full window, on a calendar | Space, F3, Shift+F3 |
| Find in the preview, edit it there | Ctrl+F, Shift+F4 |
| Terminal under the files | Ctrl+` |
| Find anywhere in home, in this project | Ctrl+K, Ctrl+O |
| Every file below this folder; in the tree, unfold it all | Ctrl+E |
| Only what git marks as changed | Ctrl+Shift+G |
| Recent git projects | Ctrl+Alt+P |
| Rename, several at once | F2 |
| Copy a path for a shell (right-click for it plain) | Ctrl+Shift+C |
| The menu of what is chosen | Menu, Shift+F10 |
| Undo, and its history | Ctrl+Z, Ctrl+Alt+Z |
| Click anything by its letters | Ctrl+J |
| Options | Ctrl+, |

On a Mac, Command stands where Ctrl does here. On Windows, F5 refreshes and F6 goes to the next
panel; what they do elsewhere, copying and moving to the other panel, has Alt+F5 and Alt+F6.

The first start shows a short tour, and the first start after an update shows what is
new; both are in the palette too. Opening a folder from another app while Maia runs
adds a tab to that window.

On Linux and Windows, Options > System > Updates fetches a newer release and checks it
against its checksum; `maia --update` does the same. Maia never checks on its own. On Linux it
runs the new version once before swapping it in. An install from the .deb, .rpm or pacman package gets the new
package through your package manager, after your password; an AppImage replaces itself. On
Windows the setup runs once Maia is closed, and the version you had comes back when the new one
does not start. On macOS, and for the .zip of Windows, it shows where the new version is.

Settings live in `~/.config/maia/config.json` on Linux; [docs/platforms.md](docs/platforms.md#where-its-files-are)
has the folders of Windows and macOS.

## When something goes wrong

Maia writes a line to `crash.log`, in `~/.local/state/maia` on Linux and in the folder that
[docs/platforms.md](docs/platforms.md#where-its-files-are) names on Windows and macOS, when it crashes or cannot
start, and shows a notification if it fails before the window opens. Run it from a
terminal to see the same messages. Include that log when you report a problem.

On Linux phones, cameras and network shares open through GVFS. A phone that shows in the
sidebar but says it needs gvfs-mtp wants GVFS's MTP part (KDE Plasma doesn't install
it): `gvfs-mtp` on Arch and Fedora, `gvfs-backends` on Debian, Ubuntu and openSUSE.
Unlock the phone and choose File transfer when it asks what the USB connection is for.

## What it does with your files

- What Maia writes goes to a new file first and takes the old one's place when it is complete. Moving to
  another disk deletes the original only after the copy was checked. Undo takes back what Maia did, also
  after a restart.
- Deleting puts a file into the trash of the system. Where that cannot take it, Maia says so and leaves it.
  Deleting for good is a command of its own that asks.
- Programs that open a file for a preview or a conversion run without the network, and can change nothing
  but their own result, on Linux (5.19 and later) and macOS. Windows cannot do that for them, so Maia does not
  start them there for a preview.
- Maia uses the network when you ask for it: checking for updates, GitHub, servers you connect to. It
  sends nothing about you.

The files it keeps for itself are listed in [docs/files.md](docs/files.md).

## Development

[ARCHITECTURE.md](ARCHITECTURE.md) says how Maia is built and [docs/development.md](docs/development.md)
how to work on it. [CONTRIBUTING.md](CONTRIBUTING.md) says which contributions Maia takes.

```bash
cargo xtask check    # formatting, lints, tests and the repository's own rules
tools/window.sh      # a real window on a screen of its own, for checking by eye
tools/build.sh       # the small release build (nightly, rust-src and lld)
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). The interface icons are [Lucide](https://lucide.dev), under the
ISC license, and the fonts Google Sans Flex and JetBrains Mono, under the SIL Open Font License. They keep
their own licenses, in `assets/`, and so do the Rust crates Maia is built from:
[assets/THIRD-PARTY-NOTICES.txt](assets/THIRD-PARTY-NOTICES.txt) lists each with its license text
(`tools/notices.py` writes it).
