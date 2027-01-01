<div align="center">

<img src="assets/maia.png" alt="" width="136" height="136">

# Maia

**A fast file manager for Linux, Windows and macOS that keeps your hands on the keys.**

[Download](#install) &nbsp;·&nbsp; [What it does](#what-it-does) &nbsp;·&nbsp; [Keys](#keys) &nbsp;·&nbsp; [Your files](#what-it-does-with-your-files) &nbsp;·&nbsp; [Docs](docs/platforms.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/window-dark.webp">
  <img src="docs/images/window-light.webp" alt="Two panels side by side: a list of documents and a folder of pictures">
</picture>

<br>

</div>

Split panels, tabs, live filtering, previews, git, a terminal and file operations in the background, in one
program of about 27 MB. It opens in about a tenth of a second and stands still, drawing nothing, while nothing
changes. Written in Rust with [Rune](https://github.com/anomalyco/rune).

<p align="center">
  <a href="https://buymeacoffee.com/e_gurl">
    <img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Support Maia on Buy Me a Coffee" width="174" height="48">
  </a>
</p>

## A look inside

<table>
  <tr>
    <td width="50%"><img src="docs/images/preview.webp" alt="A picture beside the list of its folder"><br><b>See it without opening it.</b> Pictures, PDFs, code, office documents, archives and more.</td>
    <td width="50%"><img src="docs/images/history.webp" alt="The files of a project beside its git history"><br><b>Git beside your files.</b> History, branches, and changes to stage and commit.</td>
  </tr>
  <tr>
    <td><img src="docs/images/terminal.webp" alt="A terminal with a coloured prompt under the files"><br><b>A terminal that follows you.</b> It goes where the panel above it goes.</td>
    <td><img src="docs/images/palette.webp" alt="The palette with the commands that match two letters"><br><b>Every command, a few letters away.</b> With its key, which you can change.</td>
  </tr>
  <tr>
    <td><img src="docs/images/stack.webp" alt="The pictures of a folder as a stack of cards"><br><b>Folders your way.</b> A table, a tree, columns, icons, or a stack of cards.</td>
    <td><img src="docs/images/windows-menu.webp" alt="The menu of a folder in the Windows style"><br><b>At home on Windows.</b> A style of its own there, if you want it.</td>
  </tr>
</table>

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

## Install

Take the file for your system from the [latest release](https://github.com/yappologistic/Maia/releases/latest).
Each is there for x86_64 and ARM64:

| | File | How |
|---|---|---|
| **Windows** 10 (1809), 11 | `Maia-VERSION-windows-x86_64-setup.exe` | run it: it installs for you alone, without an administrator |
| | `Maia-VERSION-windows-x86_64.zip` | unpack it anywhere and run `maia.exe` |
| **macOS** 13 and later, Apple silicon and Intel | `Maia-VERSION-macos-universal.dmg` | open it and drag Maia to Applications |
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

<details>
<summary><b>Build it yourself</b></summary>

To build it yourself you need [rustup](https://rustup.rs), which fetches the right Rust, and a C
linker (on Windows the Build Tools for Visual Studio, on macOS `xcode-select --install`):

```bash
git clone https://github.com/yappologistic/Maia.git
cd Maia
cargo build --release
```

</details>

<details>
<summary><b>More for Linux</b>: opening folders in Maia, and the Open and Save dialog of other programs</summary>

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

</details>

<details>
<summary><b>Programs it works with</b></summary>

Maia uses these when they are installed and works without them: `bsdtar` and `7z`
(archives), `ffmpeg` (video, sound, music tags), poppler (PDFs), LibreOffice (the
pages of Office documents, whose text is shown without it), ImageMagick (editing and converting pictures), `exiftool` (what cameras write into
pictures), `git`, `gh` (the GitHub page), `gio`, `sshfs`, `rclone`, `jmtpfs` and `gphotofs`
(servers, phones and cameras), `udisksctl` (drives), `pkexec` (administrator retries), `lp`
(printing), `sqlite3`, `ollama` (search by meaning) and your desktop's thumbnailers.

</details>

<details>
<summary><b>New in 0.8</b>, and coming from 0.7</summary>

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

</details>

## Use

```bash
maia [PATH...]    # maia --help lists the options
```

Start typing to filter the folder you are in. The filter also takes conditions:
`size>100M`, `modified<7d` (and `created`, `accessed`), `tag:red`, `type:pictures`,
`ext:jpg,png`, `owner:root`, `*.rs`, `/^IMG_\d+/`, a `"quoted phrase"`. `a | b` (or
`OR`) is either, `-draft` (or `NOT`) leaves out, and parentheses group. Save as Smart
Folder keeps the whole filter in the sidebar. Every command is in the palette,
Ctrl+Shift+P, with its hotkey, and every hotkey can be changed there.

### Keys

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

The first start shows a short tour with a small window to try the keys in; no real file is touched
there. After an update a notice leads to What's New. Both are in the palette too. Opening a folder from another app while Maia runs
adds a tab to that window.

Options > System > Updates fetches a newer release and checks it
against its checksum; `maia --update` does the same. Once a day Maia asks GitHub whether there is a
newer one and tells you; it installs nothing until you say so, and Options > System turns the
asking off. On Linux it
runs the new version once before swapping it in. An install from the .deb, .rpm or pacman package gets the new
package through your package manager, after your password; an AppImage replaces itself. On
Windows and macOS the new one is put in place once Maia is closed, and the version you had comes back when
the new one does not start. For the .zip of Windows, and a Maia on a Mac that is in no folder you may write
to, it shows where the new version is.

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
- Maia uses the network when you ask for it: updates, GitHub, servers you connect to. On its own it only
  asks GitHub once a day whether a newer version is out, which Options > System turns off. It sends nothing
  about you.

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
(`tools/notices.py` writes it). Maia's own icon, the cat in a folder, was made for
Maia and has its license.
