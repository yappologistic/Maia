//! The line at the foot of a panel: what is in the folder, what is chosen, and the room left.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::say;
use maia_config::Command;
use maia_ui::{IconButton, Look, icons, key_caps, line, spinner, style};
use rune::{Color, El, Tx};

use super::kinds;
use crate::app::App;
use crate::files;
use crate::keys;
use crate::list::Mode;
use crate::panel::Panel;
use crate::tab::Tab;

/// A panel less wide than this has no room for more than words.
const NARROW: f32 = 420.0;

/// Folders whose sizes are added up for the foot, which is written anew with every picture.
const MANY: usize = 200;

/// The foot of `panel`.
pub fn foot(app: &App, panel: &Panel, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let tab = panel.tab();
    let is_chosen = !tab.choice.marks.is_empty();
    let left = if is_chosen {
        chosen(app, tab)
    } else {
        listed(app, tab)
    };
    let mut taken = EDGES;
    let busy = tab.is_busy().then(|| spinner(look, 12.0, c.quiet));
    let room = app
        .room_at(&tab.path)
        .filter(|_| tab.is_real())
        .map(|[_, free]| {
            let free = format!("{} free", say::size(free));
            taken += advance(&free);
            let free = line(free, style::META, c.quiet);
            // In a row of its own it keeps its width: the words on the left give way.
            rune::row().child(free)
        });
    // All jobs are told at the corner of the window.
    let corner = app.panels.tree.leaves().last() == Some(&panel.id);
    let jobs = corner.then(|| files::chip(app, wide < NARROW)).flatten();
    let views = (look.is_windows() && wide >= NARROW).then(|| views(app, panel));
    let end = match (&jobs, &views) {
        (Some(_), _) => 8.0,
        // The last sign is below those at the end of the bars above.
        (None, Some(_)) => 10.0,
        (None, None) => 16.0,
    };
    let waiting = (panel.id == app.panels.active())
        .then(|| waiting(app))
        .flatten();
    let ring = (wide >= NARROW).then(|| kinds::ring(look, panel)).flatten();
    let ink = if is_chosen { c.ink } else { c.quiet };
    rune::row()
        .key(format!("foot/{}", panel.id))
        .size(wide, style::FOOT)
        .pl(16.0)
        .pr(end)
        .gap(8.0)
        .items_center()
        .role("status")
        .children(ring)
        .child(waiting.unwrap_or_else(|| said(look, left, ink, wide - taken)))
        .children(busy)
        .child(rune::el().grow(1.0))
        .children(crate::git::foot_branch(app, panel, wide))
        .children(crate::git::foot_changes(app, panel, wide))
        .children(room)
        .children(views)
        .children(jobs)
}

/// What is between two things that are said in one line.
const BETWEEN: &str = " · ";

/// The room that is not for words: at both ends and between them, and what else can be there.
const EDGES: f32 = 64.0;

/// How wide `words` are at the foot, or a little more.
fn advance(words: &str) -> f32 {
    words.chars().count() as f32 * 6.6
}

/// How many of `parts` are said in `room` points: the first always, and the others whole or not.
fn whole(parts: &[&str], room: f32) -> usize {
    let mut left = room - parts.first().map_or(0.0, |first| advance(first));
    let more = parts.iter().skip(1).take_while(|part| {
        left -= advance(part) + 17.0;
        left >= 0.0
    });
    1 + more.count()
}

/// The `words` on the left, in `room` points. In the manner of Windows short lines part them, not
/// dots, and one that has no room is not begun.
fn said(look: &Look, words: String, ink: Color, room: f32) -> El {
    let part = |words: String| line(words, style::META, ink).truncate().shrink().min_w(0.0);
    if !look.is_windows() {
        return part(words);
    }
    let parts: Vec<&str> = words.split(BETWEEN).collect();
    let mut parts = parts
        .iter()
        .take(whole(&parts, room))
        .map(|words| part((*words).to_owned()));
    let first = parts.next();
    // What comes first is said the longest.
    let more = parts.map(|words| {
        rune::row()
            .shrink_by(9.0)
            .min_w(0.0)
            .gap(8.0)
            .items_center()
            .child(short_line(look))
            .child(words)
    });
    rune::row()
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .clip_rounded(0.0)
        .children(first)
        .children(more)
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
    let items = marks.iter().filter_map(|id| Some((id, tab.item(id)?)));
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for (id, item) in items {
        if item.is_folder() {
            folders.push(id);
        } else {
            files.push((id, item.size()));
        }
    }
    let is_few = folders.len() <= MANY;
    let folders: Option<HashSet<PathBuf>> = is_few.then(|| {
        folders
            .into_iter()
            .filter_map(|id| tab.path_of(id))
            .collect()
    });
    // In a tree a file can be chosen with the folder that it is in, and counts once.
    let within = |path: &Path| {
        let folders = folders.as_ref().filter(|it| !it.is_empty());
        folders.is_some_and(|it| path.ancestors().skip(1).any(|above| it.contains(above)))
    };
    if !tab.open.is_empty() {
        files.retain(|(id, _)| !tab.path_of(*id).is_some_and(|path| within(&path)));
    }
    let size = files.iter().map(|(_, size)| size).sum();
    let tops = folders
        .as_ref()
        .map(|all| all.iter().filter(|path| !within(path)));
    if let Some(size) = taken(app, size, tops) {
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
        Some(folders) => (files + folders > 0).then(|| say::size(files + folders)),
        None => (files > 0).then(|| format!("{} in files", say::size(files))),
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
    let mut parts = Vec::new();
    if shown.folders > 0 {
        parts.push(say::count(shown.folders, "folder", "folders"));
    }
    if shown.files > 0 || shown.folders == 0 {
        parts.push(say::count(shown.files, "file", "files"));
    }
    if all.folders + all.files == 0 && tab.view.hidden == 0 {
        return if tab.is_busy() {
            String::new()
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
    let folders = folders(tab);
    if let Some(size) = taken(app, shown.bytes, folders.as_ref().map(|all| all.iter())) {
        add(size);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_no_room_at_the_foot_is_left_out_whole() {
        let parts = ["4 of 11 selected", "18.4 KB in files"];
        assert_eq!(whole(&parts, 400.0), 2);
        assert_eq!(whole(&parts, 180.0), 1);
        assert_eq!(whole(&parts, 10.0), 1, "the first is cut");
        assert_eq!(whole(&["Empty"], 400.0), 1);
    }
}
