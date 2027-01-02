//! The line at the foot of a panel: what is in the folder, what is chosen, and the room left.

use std::path::PathBuf;
use std::time::Duration;

use maia_base::say;
use maia_config::Command;
use maia_ui::{IconButton, Look, icons, key_caps, line, spinner, style};
use rune::{AlignContent, Color, El, Tx};

use super::kinds;
use crate::app::App;
use crate::files;
use crate::keys;
use crate::list::Mode;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// A panel less wide than this has no room for more than words, or, beside a job, for how much is
/// free on the drive.
const NARROW: f32 = 420.0;

/// Points it needs for the two ways to look at a list to be there beside the jobs, with something
/// left for the words and the branch.
const BESIDE_JOBS: f32 = 560.0;

/// What is left for the words on the left before the name of the branch gives way.
const WORDS: f32 = 48.0;

/// Words of fewer letters, as "Empty" or none while a folder is read, are no wider than that. They
/// keep the width they have, so what follows them stays beside them.
const FEW: usize = 10;

/// Folders whose sizes are added up for the foot, which is written anew with every picture.
const MANY: usize = 200;

/// The foot of `panel`.
pub fn foot(app: &App, panel: &Panel, wide: f32) -> El {
    let look = &app.look;
    if look.is_mac() {
        return super::mac::foot(app, panel, wide);
    }
    let c = &look.colors;
    let tab = panel.tab();
    let is_chosen = !tab.choice.marks.is_empty();
    let left = if is_chosen {
        chosen(app, tab)
    } else {
        listed(app, tab)
    };
    let busy = tab.is_busy().then(|| spinner(look, 12.0, c.quiet));
    // All jobs are told at the corner of the window.
    let corner = app.panels.tree.leaves().last() == Some(&panel.id);
    let jobs = corner.then(|| files::chip(app, wide < NARROW)).flatten();
    let room = app
        .room_at(&tab.path)
        .filter(|_| tab.is_real() && (jobs.is_none() || wide >= NARROW))
        .map(|[_, free]| {
            let free = format!("{} free", say::size(free));
            let free = line(free, look.caption(), c.quiet);
            // In a row of its own it keeps its width: the words on the left give way.
            rune::row().child(free)
        });
    let least = if jobs.is_some() { BESIDE_JOBS } else { NARROW };
    let views = (look.is_windows() && wide >= least).then(|| views(app, panel));
    let end = match (&jobs, &views) {
        (Some(_), _) => 8.0,
        // The last sign is below those at the end of the bars above.
        (None, Some(_)) => 10.0,
        (None, None) => 16.0,
    };
    let waiting = (panel.id == app.panels.active())
        .then(|| waiting(app))
        .flatten();
    // Only the words are there in the manner of Windows. They say the kinds when they are pointed at.
    let ring = (wide >= NARROW && !look.is_windows())
        .then(|| kinds::ring(look, panel))
        .flatten();
    let ink = if is_chosen { c.ink } else { c.quiet };
    let words = || {
        let words = said(look, panel.id, left, ink);
        if look.is_windows() && !is_chosen {
            kinds::told(look, panel, words)
        } else {
            words
        }
    };
    rune::row()
        .key(format!("foot/{}", panel.id))
        .size(wide, style::FOOT)
        .pl(16.0)
        .pr(end)
        .gap(8.0)
        .items_center()
        .role("status")
        .children(ring)
        .child(waiting.unwrap_or_else(words))
        .children(busy)
        .child(rune::el().grow(1.0))
        .children(crate::git::foot_branch(app, panel, wide))
        .children(crate::git::foot_changes(app, panel, wide))
        .children(room)
        .children(views)
        .children(jobs)
}

/// What the foot says in the style of macOS, which puts it in other places.
pub(super) struct Said {
    /// What is in the folder, or of what is chosen in it.
    pub words: String,
    /// The room that is left.
    pub free: Option<String>,
    /// The keys of a command that has several.
    pub waiting: Option<El>,
    /// Something is read.
    pub busy: Option<El>,
}

/// What the foot of `panel` says.
pub(super) fn said_of(app: &App, panel: &Panel) -> Said {
    let (look, tab) = (&app.look, panel.tab());
    let words = if tab.choice.marks.is_empty() {
        listed(app, tab)
    } else {
        chosen(app, tab)
    };
    let room = app.room_at(&tab.path).filter(|_| tab.is_real());
    Said {
        words: words.replace(BETWEEN, ", "),
        free: room.map(|[_, free]| app.sized(free)),
        waiting: (panel.id == app.panels.active())
            .then(|| waiting(app))
            .flatten(),
        busy: tab
            .is_busy()
            .then(|| spinner(look, 12.0, look.colors.quiet)),
    }
}

/// What is between two things that are said in one line.
const BETWEEN: &str = " · ";

/// How high a line of words is there.
const HIGH: f32 = 20.0;

/// The `words` on the left of the foot of the panel `id`. In the manner of Windows short lines part
/// them, not dots, and one that has no room is left out whole: it goes on to a line below, which is
/// not seen. So only the first is ever cut.
fn said(look: &Look, id: Id, words: String, ink: Color) -> El {
    let part = |words: String| line(words, look.caption(), ink).truncate().shrink();
    let is_short = words.chars().count() < FEW;
    let least = |el: El| {
        if is_short {
            el.shrink_by(0.0)
        } else {
            el.shrink().min_w(WORDS)
        }
    };
    if !look.is_windows() {
        return least(part(words));
    }
    let parts = words.split(BETWEEN).enumerate().map(|(at, words)| {
        rune::row()
            .h(HIGH)
            .shrink()
            .min_w(0.0)
            .gap(8.0)
            .items_center()
            .children((at > 0).then(|| short_line(look)))
            .child(part(words.to_owned()).min_w(0.0))
    });
    least(rune::row())
        .key(format!("said/{id}"))
        .h(HIGH)
        .gap(8.0)
        .flex_wrap()
        .align_content(AlignContent::Start)
        .clip_rounded(0.0)
        .children(parts)
}

fn short_line(look: &Look) -> El {
    let line = rune::el().size(look.hair(), look.seen(12.0));
    line.fill(look.colors.line).a11y_hidden()
}

/// Two small buttons for the two ways to look at a list that are changed between most, of which
/// the one that holds is lit.
fn views(app: &App, panel: &Panel) -> El {
    let (look, id, mode) = (&app.look, panel.id, panel.tab().mode());
    let all = [
        (Command::ViewDetails, &icons::LIST, mode == Mode::Details),
        (
            Command::ViewLarge,
            &icons::LAYOUT_GRID,
            matches!(mode, Mode::Tiles(_)),
        ),
    ];
    let buttons = all.map(|(command, icon, is_on)| {
        let about = command.info();
        IconButton::new(look, format!("{id}/foot/{}", about.id), icon, about.title)
            .keys(keys::caps(&app.keymap, command))
            .size(24.0)
            .on(is_on)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.panels.focus(id);
                app.run(command, tx);
            })
            .el()
    });
    rune::row()
        .ml(4.0)
        .gap(2.0)
        .items_center()
        .children(buttons)
}

/// The keys pressed so far of a command that has several, which stand here until the next.
fn waiting(app: &App) -> Option<El> {
    let look = &app.look;
    let so_far = app.input.pressed.so_far().iter();
    let keys: Vec<String> = so_far.flat_map(|key| key.parts()).collect();
    (!keys.is_empty()).then(|| {
        rune::row()
            .gap(8.0)
            .items_center()
            .child(key_caps(look, &keys))
            .child(line("and then?", style::META, look.colors.quiet))
    })
}

/// "3 of 40 selected · 5.6 GB".
fn chosen(app: &App, tab: &Tab) -> String {
    let marks = &tab.choice.marks;
    let of = say::number(tab.view.items.len() as u64);
    let mut words = format!("{} of {of} selected", say::number(marks.len() as u64));
    let added = tab.added(MANY);
    let folders = added.folders.as_ref().map(|all| all.iter());
    if let Some(size) = taken(app, added.files, folders) {
        words.push_str(BETWEEN);
        words.push_str(&size);
    }
    words
}

/// What files of this size take together with `folders`. What is in those is not known at first,
/// or never, and too many are not looked at: then it is said of the files alone.
fn taken<'a>(
    app: &App,
    files: u64,
    folders: Option<impl Iterator<Item = &'a PathBuf>>,
) -> Option<String> {
    let knowledge = &app.engines.knowledge;
    let add = |sum: u64, path: &PathBuf| Some(sum + knowledge.total_by_now(path)?.size);
    let folders = folders.and_then(|mut all| all.try_fold(0, add));
    match folders {
        Some(folders) => (files + folders > 0).then(|| app.sized(files + folders)),
        None => (files > 0).then(|| format!("{} in files", app.sized(files))),
    }
}

/// The folders listed, unless there are too many. Those of open folders are in these.
fn folders(tab: &Tab) -> Option<Vec<PathBuf>> {
    if tab.view.shown.folders > MANY || tab.view.items.len() > MANY * 100 {
        return None;
    }
    let items = tab.view.items.iter();
    let folders = items.filter(|id| tab.item(**id).is_some_and(|item| item.is_folder()));
    let paths = folders.filter_map(|id| tab.path_of(*id));
    Some(
        paths
            .filter(|path| path.parent() == Some(tab.listing.root()))
            .collect(),
    )
}

/// "12 folders, 34 files · 5.6 GB · 3 hidden".
fn listed(app: &App, tab: &Tab) -> String {
    let (shown, all) = (tab.view.shown, tab.view.all);
    if tab.shows_drives() {
        return if tab.is_busy() {
            String::new()
        } else {
            say::count(shown.folders, "drive", "drives")
        };
    }
    // Finder counts all together, and says no size.
    let is_mac = app.look.is_mac();
    let mut parts = Vec::new();
    if is_mac {
        parts.push(say::count(shown.folders + shown.files, "item", "items"));
    } else {
        if shown.folders > 0 {
            parts.push(say::count(shown.folders, "folder", "folders"));
        }
        if shown.files > 0 || shown.folders == 0 {
            parts.push(say::count(shown.files, "file", "files"));
        }
    }
    if all.folders + all.files == 0 && tab.view.hidden == 0 {
        // What is in a folder that cannot be read is not known.
        return if tab.is_busy() || tab.trouble.is_some() {
            String::new()
        } else if is_mac {
            say::count(0, "item", "items")
        } else {
            "Empty".into()
        };
    }
    let mut words = parts.join(", ");
    if tab.more {
        let most = say::number(maia_fs::gather::MOST.into());
        words = format!("{words} of the first {most} items");
    }
    let mut add = |more: String| {
        words.push_str(BETWEEN);
        words.push_str(&more);
    };
    if !is_mac {
        let folders = folders(tab);
        if let Some(size) = taken(app, shown.bytes, folders.as_ref().map(|all| all.iter())) {
            add(size);
        }
    }
    // A list of what is in all folders never has the folders themselves.
    let settings = &tab.settings;
    let missing =
        |wanted: bool, all: usize, shown: usize| if wanted { all - shown.min(all) } else { 0 };
    let filtered = missing(
        settings.show_folders && !tab.flat,
        all.folders,
        shown.folders,
    ) + missing(settings.show_files, all.files, shown.files);
    let closed = tab.view.groups.iter().filter(|group| group.closed);
    let folded: usize = closed.map(|group| group.count).sum();
    let filtered = filtered.saturating_sub(folded);
    if folded > 0 {
        add(format!("{} in closed groups", say::number(folded as u64)));
    }
    if tab.view.hidden > 0 && tab.view.hidden >= filtered {
        // Nearly every folder of macOS has something hidden, of which Finder does not speak.
        if is_mac {
            return words;
        }
        add(format!("{} hidden", say::number(tab.view.hidden as u64)));
    } else if filtered > 0 {
        add(format!("{} filtered out", say::number(filtered as u64)));
    }
    match (settings.show_folders || tab.flat, settings.show_files) {
        (false, true) => add("folders hidden".into()),
        (true, false) => add("files hidden".into()),
        _ => {}
    }
    if tab.deep.is_going() {
        add("opening folders, Escape stops".into());
    } else if tab.is_unfolded_in_part() {
        let most = say::number(crate::tab::MOST_OPEN as u64);
        add(format!("only {most} folders opened"));
    }
    if let Some(walked) = tab.walked {
        add(format!("read in {}", in_seconds(walked)));
    }
    words
}

/// "0.42 s", or "2:05" for what took minutes.
fn in_seconds(time: Duration) -> String {
    let seconds = time.as_secs_f64();
    if seconds < 10.0 {
        format!("{:.2} s", seconds.max(0.01))
    } else if seconds < 60.0 {
        format!("{seconds:.0} s")
    } else {
        maia_base::time::length(time.as_secs())
    }
}
