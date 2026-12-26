//! The line at the foot of a panel: what is in the folder, what is chosen, and the room left.

use std::time::Duration;

use maia_base::say;
use maia_ui::{key_caps, line, spinner, style};
use rune::El;

use super::kinds;
use crate::app::App;
use crate::files;
use crate::panel::Panel;
use crate::place;
use crate::tab::Tab;

/// A panel less wide than this has no room for more than words.
const NARROW: f32 = 420.0;

/// The foot of `panel`.
pub fn foot(app: &App, panel: &Panel, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let tab = panel.tab();
    let (count, size) = chosen(tab);
    let left = if count > 0 {
        let of = say::number(tab.view.items.len() as u64);
        let mut words = format!("{} of {of} selected", say::number(count as u64));
        if size > 0 {
            words.push_str(" · ");
            words.push_str(&say::size(size));
        }
        words
    } else {
        listed(tab)
    };
    let busy = tab.is_busy().then(|| spinner(look, 12.0, c.quiet));
    let room = app
        .room_at(&tab.path)
        .filter(|_| tab.is_real())
        .map(|[_, free]| line(format!("{} free", say::size(free)), style::META, c.quiet));
    // All jobs are told at the corner of the window.
    let corner = app.panels.tree.leaves().last() == Some(&panel.id);
    let jobs = corner.then(|| files::chip(app, wide < NARROW)).flatten();
    let end = if jobs.is_some() { 8.0 } else { 16.0 };
    let waiting = (panel.id == app.panels.active())
        .then(|| waiting(app))
        .flatten();
    let ring = (wide >= NARROW).then(|| kinds::ring(look, panel)).flatten();
    let ink = if count > 0 { c.ink } else { c.quiet };
    rune::row()
        .key(format!("foot/{}", panel.id))
        .size(wide, style::FOOT)
        .pl(16.0)
        .pr(end)
        .gap(8.0)
        .items_center()
        .role("status")
        .children(ring)
        .child(
            waiting.unwrap_or_else(|| line(left, style::META, ink).truncate().shrink().min_w(0.0)),
        )
        .children(busy)
        .child(rune::el().grow(1.0))
        .children(crate::git::foot_branch(app, panel, wide))
        .children(room)
        .children(jobs)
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

/// How many items are chosen, and what the files among them take.
fn chosen(tab: &Tab) -> (usize, u64) {
    let sizes = tab.choice.marks.iter().filter_map(|id| tab.item(id));
    let size = sizes
        .filter(|item| !item.is_folder())
        .map(|item| item.size())
        .sum();
    (tab.choice.marks.len(), size)
}

/// "12 folders, 34 files · 5.6 GB · 3 hidden".
fn listed(tab: &Tab) -> String {
    let (shown, all) = (tab.view.shown, tab.view.all);
    if place::is_computer(&tab.path) {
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
        words.push_str(" · ");
        words.push_str(&more);
    };
    if shown.bytes > 0 {
        add(say::size(shown.bytes));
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
