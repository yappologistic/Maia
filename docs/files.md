# The files Maia keeps

The paths are those of Linux, where Maia follows the XDG folders; [platforms.md](platforms.md) says where
the same folders are on Windows and macOS. Every file is written beside the old one first and then takes its name,
so that a crash or a full disk leaves the old one as it was.

| File | What is in it |
| --- | --- |
| `~/.config/maia/config.json` | the settings, custom actions and changed keys |
| `~/.local/share/maia/userdata.json` | bookmarks, recent files, views of folders, layouts, tags, smart folders |
| `~/.local/state/maia/session.json` | the last window: its panels, tabs, size and place |
| `~/.local/state/maia/undo.json` | what can be undone and redone, so that a restart does not take it away |
| `~/.local/share/maia/picker-folder` | the folder that the Open and Save window was last in |
| `~/.local/share/maia/previous-file-chooser.json` | what `--unset-picker` gives back to the desktop |
| `~/.local/state/maia/crash.log` | where Maia was when it crashed; it stays on this computer |
| `~/.cache/thumbnails/` | thumbnails, shared with other programs as freedesktop.org describes |
| `~/.cache/maia/` | what can be worked out again; it can be deleted at any time |

What changes how a file is written:

- Several windows share `config.json` and `userdata.json`. Each writes only what it changed, into what is
  there by then, with the folder locked meanwhile. Where two changed the same thing, the later one stays.
- They share `undo.json` in the same way: each change has an `id`, and `gone` lists those that were taken
  back, so that no window offers them again.
- `session.json` is written every few seconds while something changed, so that a crash costs little.
- A setting that is not in the file has its default. One that Maia does not know is left out the next
  time, with everything it does know kept.
- A value that makes no sense costs that value and not the file.
- A file with something in it that Maia cannot read is copied to `config.json.bak` before a new one is
  written.
- Older names keep being read. The tests in `maia-config` hold files as older versions wrote them.

Nothing else is written outside the folders a person works in. Copies in progress are named
`.NAME….maia-part` in the folder they are for, and are cleaned up when the job ends. One that a
crash or a power cut left there may be deleted by hand once no Maia is at work in that folder. Look
into it first: where a disk cannot swap two names, it can be the old version of the file.
