# How Maia is built

Maia is a Cargo workspace. One crate draws, the others work, and the crates that work know nothing of
the window. This page says what is where, what may use what, and what has to stay true.

## The crates

| Crate | What it does |
| --- | --- |
| `maia` | the window: state, views, keys, dialogs, and the engines tied together |
| `maia-ui` | buttons, fields, menus, dialogs, icons, type and spacing |
| `maia-glass` | glass as macOS 26 draws it, which bends and blurs what is behind it; it knows nothing of Maia |
| `maia-theme` | the themes, and every colour that comes from them |
| `maia-fs` | folders: reading, sorting, grouping, filtering, watching, adding up |
| `maia-ops` | everything that changes files, and taking it back |
| `maia-find` | everything that looks through many files |
| `maia-git` | git and GitHub |
| `maia-text` | text: reading, changing, comparing, colouring, tables, trees, databases |
| `maia-media` | pictures, films, sound, documents, fonts: thumbnails, previews, facts |
| `maia-term` | the terminal: shells, what they print, what is typed |
| `maia-desktop` | the desktop around it: opening files, drives, shares, portals, updates |
| `maia-config` | settings, bookmarks, sessions, commands and their keys |
| `maia-base` | what all of them need: paths, workers, running programs, writing files safely |
| `maia-testkit` | what tests need: folders, stand-ins for programs, and what a computer may lack |
| `xtask` | the checks of this repository; it has no dependencies |

`maia` uses all of them. The engines use `maia-base`, some of them `maia-fs`, and never another one.
Nothing but `maia`, `maia-ui` and `maia-glass` may use Rune's window. `cargo xtask tidy` holds the order.

## A frame

[Rune](https://github.com/anomalyco/rune) keeps the state, `App`, and calls `view::view` for a tree of
elements when something has changed. It draws nothing while nothing changes.

1. A key, a press or an engine changes `App`. Keys come through `input.rs`, clicks on the items of a
   list through `pointer.rs`. Nearly everything a person can do is a `Command`, and `act.rs` runs commands
   and says whether they are possible now.
2. An engine that has something new calls its `Wake`. Rune then asks `App::poll`, which takes what is
   there from each engine and says whether anything on the screen is different.
3. The view builds only what can be seen. Lists are virtual: a folder with a million files builds
   as many rows as one with fifty.

Views read state. They do not read files, start programs or wait for a lock that work is done under.

## Where work happens

- **Lists.** `maia_fs::gather` reads a folder on several threads and hands over batches. A `Listing`
  keeps them, some 60 bytes an item with its name. `view::build` turns a listing and an `Ask`,
  which is everything the list depends on, into a `View`: the numbers of the items in the order they are
  shown. It is a pure function. Short lists are worked out at once, long ones on a worker, and the last
  one asked for wins.
- **Changes to files.** `maia_ops::Engine` takes a `Task` and gives a `Job`: progress, questions, pause,
  cancel, and an `Outcome` with a `Record` that undoes it. The interface never touches a file itself.
- **Everything else** is an errand on a small pool, or an engine with a thread of its own. Each can be
  cancelled, each has a bound on what it keeps, and each is stopped by dropping it.

## Linux, Windows and macOS

The program is the same on each, and only folders called `sys` know which one it runs on. In such a
folder `linux/`, `windows/` and `macos/` have the same modules with the same functions, and `sys/mod.rs`
takes one. What two of them share is in `unix/`, or in `native/` and `others/` for those that are not
Linux. The rest of the crate calls these functions and never asks. `cargo xtask tidy` refuses the name of
a system, and the crates that call one, everywhere else but in tests.

- `maia-base/src/sys` is the foundation, and the only place with `unsafe`: an open folder, programs with
  all they start, the confinement, the terminal, watching, what a disk is.
- Other crates have a `sys` of their own for what only they do: how deleting is taken back in `maia-ops`,
  which program opens a file in `maia-desktop`.
- `maia_base::can` has one constant for each thing that not every system can do. Whoever draws asks that
  one, never which system it is, and a control that can do nothing is not on the screen.
- `maia_base::words` has what a person calls things there: Trash or Recycle Bin, Finder or Explorer.

What it does to a computer is held to the rules in [docs/platforms.md](docs/platforms.md).

## What must always hold

**Nothing is lost.** What Maia writes goes to a new file beside the old one, reaches the disk, and only
then takes its name. What would be replaced goes to the trash when a person says "replace"; only where a
disk can have no trash is it deleted, and the outcome of the job says so. A move
between disks deletes the original after the copy is complete and was checked. A path is opened from the
folder it was found in and links in it are not followed, so that nobody can lead a job elsewhere while
it runs.

**Files are never trusted.** Every reader has a limit on size, depth and time. Names are shown with
control and direction characters made visible. Archives cannot write outside of the folder they are
extracted to. Programs run through `maia_base::tool`, by their full path and without a shell, with
options that cannot be mistaken for names and with a time limit. Those that open a file which may come
from a stranger are `confined`: no network, no other program to talk to, no new rights, and nothing to
write but their own result, as far as the kernel can do that. They can still read what the person can.
The one that plays sound has to reach the desktop, so it gets samples and never the file. Thumbnailers
that other programs installed are the exception, since some of them build a sandbox of their own. Git
runs without the hooks, filters and programs that a repository brings with it, until the person was
shown them and agreed. `maia-git/src/guard.rs` finds these programs, and `reach.rs` what would have git call
another computer.

**The window answers.** Nothing on the thread that draws takes longer than a frame, and work that a
person no longer waits for is cancelled.

**What was written stays readable.** The files in [docs/files.md](docs/files.md) are read as every
version since 0.1 wrote them.

## The window's own parts

All of it is in `crates/maia/src`. Where to begin:

| To find | Look in |
| --- | --- |
| where the window is drawn | `view.rs`, then `beside.rs` for the body of a panel |
| what a key does | `input.rs`; which command it is bound to, `keys.rs` |
| what a click on an item does | `pointer.rs`; dragging, `files/carry.rs` |
| what a command does | `act.rs`, which hands it to the module it belongs to |
| where a change to files begins, and what follows when it is over | `jobs.rs` |
| where a page beside or in place of a list comes from | `page.rs` |
| what is asked of the disk or a program without waiting | `later.rs`, and the engines in `engines.rs` |

- `app.rs` is the state. A feature keeps its state in a module of its own, and plugs in with a field in
  `App`, an arm in `act.rs` and a line in `poll`. What is open over the window, held in the hand or
  begun in the lists is in three groups of fields in `state.rs`.
- `panels.rs` is the tree of splits, `panel.rs` a panel with tabs, `tab.rs` a place with what was read
  of it. `frame.rs` works out where everything lies; drawing, dragging and keys all read it there.
- `list/` has the ways to show a list: `details.rs`, which is also the tree, `names.rs` and `tiles.rs`. All of
  them ask `flow.rs` where an item is. `views/` has the ways that are no list: the columns, the stack of cards,
  the calendar.
- `dialog.rs` is the trait of what opens over the window, `popup.rs` are menus.
- `git/` has the pages of git and GitHub. `page/` is what a tab holds: `history/` or `changes/`, and
  beside it `reader/`, the commit or comparison that is read. `github/` is the page of what a person did
  there. `parts.rs` has what their lists and bars share.
- `terminal/` draws the shells of `maia-term` and gives them the keys. What Maia keeps for itself is in `keys.rs`.
- `scenes.rs` puts the window into the states that pictures and tests look at.

## Adding to it

- **A command:** a line in `maia-config/src/commands.rs`, an arm in the module it belongs to. The palette,
  the key editor and menus know it from there. A test fails while nothing runs it.
- **A shape:** `maia-ui` has three styles, Maia's own, that of Windows 11 and that of macOS 26, and
  `maia-ui/src/shape.rs` says where they differ. A part asks the look there and never which system it runs
  on. `manner.rs` in `maia` says where the other two can be had and turns them on.
- **Glass:** say what kind and shape it is with `maia_glass::Glass` and put it on an element. The element
  keeps its place, size and children. It is for what floats over the files, such as the toolbar, the
  sidebar and menus, and never for the files themselves.
- **A movement:** changes are seen at once. What glides when "Smooth animations" is on is in
  `maia-ui/src/motion.rs`, with all times and curves; what is done never waits for it.
- **A theme:** a row in `maia-theme/src/table.rs`. Tests check that its text can be read.
- **A tool that Maia runs:** through `maia_base::tool::Tools`, with a limit, and a sentence for the person
  when it is missing.
