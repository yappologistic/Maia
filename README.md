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

## Install

The [latest release](https://github.com/yappologistic/Maia/releases/latest) has these, each for x86_64
and ARM64:

| | File | How |
|---|---|---|
| **Windows** 10 (1809), 11 | `Maia-VERSION-windows-x86_64-setup.exe` | run it: it installs for you alone, without an administrator |
| | `Maia-VERSION-windows-x86_64.zip` | unpack it anywhere and run `maia.exe` |
| **macOS** 13 and later | `Maia-VERSION-macos.dmg` | open it and drag Maia to Applications |
| **Debian**, Ubuntu, Mint, Pop!_OS | `maia_VERSION_amd64.deb` | `sudo apt install ./maia_*.deb` |
| **Fedora**, RHEL, openSUSE | `maia-VERSION-1.x86_64.rpm` | `sudo dnf install ./maia-*.rpm` |
| **Arch**, Manjaro, EndeavourOS | `maia-VERSION-1-x86_64.pkg.tar.zst` | `sudo pacman -U maia-*.pkg.tar.zst` |
| **Any Linux** | `Maia-VERSION-x86_64.AppImage` | make it executable and run it |
| | `maia-VERSION-linux-x86_64.tar.gz` | unpack and run `install.sh` (to `~/.local`, or `/usr/local` as root) |
| | `maia-linux-x86_64` | the program alone: run it with `--install` |

Maia is not signed with a paid certificate, so Windows and macOS ask before they start it the first time.
[docs/platforms.md](docs/platforms.md) says how to answer, what Maia writes to a computer, how it is
removed, and what differs between the systems.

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
(archives), `ffmpeg` (video, sound, music tags), poppler (PDFs), LibreOffice (Office
documents), ImageMagick (editing and converting pictures), `exiftool` (what cameras write into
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
`OR`) is either, `-draft` (or `NOT`) leaves out, and parentheses group. Save As Smart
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
| Copy a path, quoted (right-click for it plain) | Ctrl+Shift+C |
| The menu of what is chosen | Menu, Shift+F10 |
| Undo, and its history | Ctrl+Z, Ctrl+Alt+Z |
| Click anything by its letters | Ctrl+J |
| Options | Ctrl+, |

The first start shows a short tour, and the first start after an update shows what is
new; both are in the palette too. Opening a folder from another app while Maia runs
adds a tab to that window.

On Linux, Options > System > Updates fetches a newer release, checks it
against its checksum and runs it once before swapping it in; `maia --update` does the
same. Maia never checks on its own. An install from the .deb, .rpm or pacman package gets the new
package through your package manager, after your password; an AppImage replaces itself. Settings live in `~/.config/maia/config.json`.

## When something goes wrong

Maia writes a line to `~/.local/state/maia/crash.log` when it crashes or cannot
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
- Programs that open a file for a preview or a conversion run without the network, and can change nothing
  but their own result, where the kernel supports that (Linux 5.19 and later).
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
