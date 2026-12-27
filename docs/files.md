# The files Maia keeps

The paths are those of Linux, where Maia follows the XDG folders; [platforms.md](platforms.md) says where
the same folders are on Windows and macOS. Every file is written beside the old one first and then takes its name,
so that a crash or a full disk leaves the old one as it was.

| File | What is in it |
| --- | --- |
| `~/.config/maia/config.json` | the settings, custom actions and changed keys |
| `~/.local/share/maia/userdata.json` | what Maia remembers: bookmarks, recent files and the folders gone to most, views of folders, layouts, marks, tags, smart folders, addresses of servers without a password, and what was starred, pinned or folded |
| `~/.local/state/maia/session.json` | the last window: its panels and tabs, its size and place, the sidebar, the height of the terminal, and how much of a panel a page beside the list takes |
| `~/.local/state/maia/undo.json` | what can be undone and redone, so that a restart does not take it away |
| `~/.local/state/maia/unsaved/` | texts that were being edited when the session ended and nobody could be asked. The next start shows them, and they stay until a person deletes them |
| `~/.local/state/maia/disks` | how full each disk was, a line a day, for the chart of its month |
| `~/.local/state/maia/growth` | the sizes of folders when they were last added up, to say what grew since |
| `~/.local/state/maia/projects` | the projects found on this computer |
| `~/.local/state/maia/meaning` | what search by meaning knows of the files, once it is turned on |
| `~/.local/state/maia/unsaved/` | what was typed in a preview and not saved when the computer was shut down; for its owner alone. Maia says so at the next start, and it stays until it is deleted there |
| `~/.local/share/maia/picker-folder` | the folder that the Open and Save window was last in |
| `~/.local/share/maia/previous-file-chooser.json`, `previous-file-manager` | what the desktop used before Maia, to give it back. Linux only |
| `~/.local/share/maia/trash.jsonl` | what Maia put in the Trash, which macOS does not tell. macOS only |
| `~/.local/state/maia/kept/` | the second names that files have for a moment while they go to the Recycle Bin. Windows only |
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
  written. Where no copy can be made the file stays as it is: Maia says so and goes on without writing.
- Older names keep being read. The tests in `maia-config` hold files as older versions wrote them.

Nothing else is written outside the folders a person works in. Copies in progress are named
`.NAME….maia-part` in the folder they are for, and are cleaned up when the job ends. One that a
crash or a power cut left there may be deleted by hand once no Maia is at work in that folder. Look
into it first: where a disk cannot swap two names, it can be the old version of the file.
