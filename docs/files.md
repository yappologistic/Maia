# The files Maia keeps

The paths are those of Linux, where Maia follows the XDG folders; [platforms.md](platforms.md) says where
the same folders are on Windows and macOS. Every file is written beside the old one first and then takes its name,
so that a crash or a full disk leaves the old one as it was.

| File | What is in it |
| --- | --- |
| `~/.config/maia/config.json` | the settings, custom actions and changed keys |
| `~/.local/share/maia/userdata.json` | what Maia remembers: bookmarks, recent files and the folders gone to most, views of folders, layouts, marks, tags, smart folders, addresses of servers without a password, what was starred, pinned or folded, and when GitHub last answered whether there is a newer version |
| `~/.local/share/maia/space-history` | how full each disk was, a line a day, for the chart of its month |
| `~/.local/share/maia/space-readings` | the sizes of folders when they were last added up, to say what grew since |
| `~/.local/state/maia/session.json` | the last window: its panels and tabs, its size and place, the sidebar, the height of the terminal, and how much of a panel a page beside the list takes |
| `~/.local/state/maia/undo.json` | what can be undone and redone, so that a restart does not take it away |
| `~/.local/state/maia/unsaved/` | texts that were being edited when the session ended and nobody could be asked, for their owner alone. The next start shows them, and they stay until a person deletes them |
| `~/.local/state/maia/projects` | the projects found on this computer |
| `~/.local/state/maia/meaning` | what search by meaning knows of the files, once it is turned on |
| `~/.local/share/maia/picker-folder` | the folder that the Open and Save window was last in |
| `~/.local/share/maia/previous-file-chooser.json`, `previous-file-manager`, `previous-file-manager.json` | what the desktop used before Maia, to give it back. Linux only |
| `~/.local/share/maia/trash.jsonl` | what Maia put in the Trash, which macOS does not tell. macOS only |
| `~/.local/share/maia/finder.json` | which programs showed files and opened folders before Maia did. macOS only, while that is turned on |
| `~/.local/state/maia/kept/` | the second names that files have for a moment while they go to the Recycle Bin. Windows only |
| `~/.local/state/maia/crash.log` | where Maia was when it crashed; it stays on this computer |
| `~/.cache/thumbnails/` | thumbnails, shared with other programs as freedesktop.org describes |
| `~/.cache/maia/` | what can be worked out again; it can be deleted at any time. On macOS an update is downloaded into `updates/`, which goes when it is over |
| `.maia-update/` beside `Maia.app` | the new version until it takes the place of the old one, and then the old one until the new one has started. Then it goes, or at the next start. macOS only |

What changes how a file is written:

- Several windows share `config.json` and `userdata.json`. Each writes only what it changed, into what is
  there by then, with the folder locked meanwhile. Where two changed the same thing, the later one stays.
- They share `undo.json` in the same way: each change has an `id`, and `gone` lists those that were taken
  back, so that no window offers them again.
- `session.json` is written every few seconds while something changed, so that a crash costs little.
- A setting that is not in `config.json` or `userdata.json` has its default. One that Maia does not know,
  as a later version may have written it, stays in the file.
- A value that makes no sense costs that value and not the file, and one of many, as the view of one
  folder, not the others. It stays until another is chosen.
- A file with something in it that Maia cannot read is copied to `config.json.bak` before a new one is
  written, and Maia says so when it starts. Where no copy can be made the file
  stays as it is: Maia says so and goes on without writing.
- `windows_style` in `config.json` is one switch for several settings: the theme, the ground of the window,
  the font, and the icons, fonts and signs of Windows. While it is on, `before_windows` has what those
  were. Turning it off puts that back for each that is still as the switch set it, and leaves
  `before_windows` empty. What a person chose meanwhile stays, whichever window they chose it in.
- On a system without that style a file in which it is on is read as if it were off, with what
  `before_windows` says. Nothing is written because of that. A choice made there for one of those settings
  counts on both systems, and the style stays on where it can be had.
- A Maia that does not know the two leaves them in the file, and one that does not know the themes
  `WindowsLight` and `WindowsDark` shows its usual one.
- `mac_style` in `config.json` turns the style of macOS on, and what it wears is in settings of its own:
  `mac_theme` (empty for the light and dark theme that belong to it), `mac_follow_system_theme`,
  `mac_alt_rows`, `mac_selection_boxes`, `mac_folders_first`, `mac_folder_sizes`, `mac_icons`, `mac_fonts`
  and `mac_signs`. While it is on, the same options are read from and written to those. The settings of every
  other look stay as they are, so the file can go to Windows or Linux and back. A Maia that does not know them leaves them in the file.
- `style_animations` in `config.json` is “Smooth animations” while `windows_style` or `mac_style` is on, and is on
  until somebody turns it off; `smooth_animations` is the same for every other look.
- The first start of 0.8 leaves `config.json` as it was beside the new one, as
  `config.json.before-0.8.0`. It is never written again and may be deleted.
- Older names keep being read. The tests in `maia-config` hold files as older versions wrote them.

Nothing else is written outside the folders a person works in. Copies in progress are named
`.NAME….maia-part` in the folder they are for, and are cleaned up when the job ends. One that a
crash or a power cut left there may be deleted by hand once no Maia is at work in that folder. Look
into it first: where a disk cannot swap two names, it can be the old version of the file.

## Coming from 0.7, and going back

All that 0.7 keeps is read by 0.8, and 0.7 reads what 0.8 writes, with one exception: it does not know the
themes Day and Night, nor a `config.json` in which none was chosen yet. It then begins with its
usual settings. Before going back, choose a theme that 0.7 has, or put the copy in the
place of the file while no Maia is open:

```sh
cp ~/.config/maia/config.json.before-0.8.0 ~/.config/maia/config.json
```

What 0.8 alone knows is gone once 0.7 has written the files. What search by meaning knew of the
files is not taken over from 0.7: once it is used, it reads them again.
