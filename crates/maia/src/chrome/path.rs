//! The path of a panel: folders to press.

use std::path::{Component, Path, PathBuf};

use maia_base::names;
use maia_base::paths;
use maia_ui::{IconButton, Look, Style, icons, line, style};
use rune::{Cursor, El, Tx};

use crate::app::App;
use crate::files;
use crate::finder::How;
use crate::panel::Panel;
use crate::place;
use crate::tab::Moment;

/// A folder on the way to a place.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Step {
    /// What it is called.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
}

/// The folders on the way to `path`. A `compact` one begins at the home folder when it is in
/// there, else at the drive it is on; others at the top.
pub(super) fn steps(path: &Path, home: &Path, drives: &[PathBuf], compact: bool) -> Vec<Step> {
    if place::is_drawn(path) {
        return vec![Step {
            name: place::name(path),
            path: path.into(),
        }];
    }
    let top = paths::top(path);
    let start = if !compact {
        top
    } else if path.starts_with(home) {
        home
    } else {
        let on = drives.iter().filter(|drive| path.starts_with(drive));
        on.max_by_key(|drive| drive.as_os_str().len())
            .map_or(top, PathBuf::as_path)
    };
    let mut steps: Vec<Step> = path
        .ancestors()
        .take_while(|above| above.starts_with(start))
        .map(|above| Step {
            name: if above == home && compact {
                "Home".into()
            } else {
                place::name(above)
            },
            path: above.into(),
        })
        .collect();
    // Where every drive has a tree of its own, the computer is above them all.
    let is_drive =
        |step: &Step| matches!(step.path.components().next(), Some(Component::Prefix(_)));
    if start == top && steps.last().is_some_and(is_drive) {
        steps.push(Step {
            name: place::name(Path::new(place::COMPUTER)),
            path: place::COMPUTER.into(),
        });
    }
    steps.reverse();
    steps
}

/// The least room there is after the path, and in its box.
const REST: f32 = 26.0;
/// The ribbon after the path, and the room around it.
const RIBBON: f32 = 26.0;
/// Room for the button that stands for the steps left out.
const DOTS: f32 = 38.0;

/// Which of the steps with these widths are shown in `room`: whether the first is, and from
/// which on the others are. The last one always is; it is where one is.
fn shown(widths: &[f32], room: f32) -> (bool, usize) {
    if widths.iter().sum::<f32>() <= room {
        return (true, 1);
    }
    let fits = |mut left: f32| {
        let from_end = widths.iter().skip(1).rev().take_while(|width| {
            left -= **width;
            left >= 0.0
        });
        widths.len() - from_end.count()
    };
    let first = widths.first().copied().unwrap_or_default();
    let with_first = fits(room - first - DOTS);
    if with_first < widths.len() {
        return (true, with_first);
    }
    (false, fits(room - DOTS).min(widths.len().saturating_sub(1)))
}

/// The sign of the first step, and the room for it.
const SIDE: f32 = 15.0;
const SIGN: f32 = 21.0;
/// The most room the name of a step takes.
const NAME: f32 = 210.0;

/// How high the path is.
fn high(look: &Look) -> f32 {
    if look.is_mac() { 26.0 } else { style::HIGH }
}

/// How wide a step is, or a little more: the name, what is around it and what stands before it.
fn width(step: &Step) -> f32 {
    step.name.chars().map(advance).sum::<f32>().min(NAME) + 30.0
}

/// How wide a letter of a path is, or a little more.
fn advance(letter: char) -> f32 {
    match letter {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | ' ' => 4.2,
        'f' | 'r' | 't' | '-' | '(' | ')' | '[' | ']' | '/' | '\\' => 5.6,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 12.0,
        'A'..='Z' => 9.4,
        // Signs of Asia and pictures are as wide as they are high.
        '\u{1100}'.. => 14.0,
        _ => 7.8,
    }
}

/// The room in which the last folder of the path of `panel` is said whole, with the box around it
/// where there is one.
pub(super) fn least_with_box(app: &App, panel: &Panel) -> f32 {
    let around = if app.look.is_windows() {
        2.0 * WITHIN
    } else {
        0.0
    };
    least(app, panel) + around
}

/// The same for the path alone.
fn least(app: &App, panel: &Panel) -> f32 {
    let steps = steps_of(app, panel);
    let above = if steps.len() > 1 { DOTS } else { SIGN };
    steps.last().map_or(0.0, width) + above + REST
}

/// The same with the name that the disk of the system has in the style that is worn.
fn named(app: &App, mut steps: Vec<Step>) -> Vec<Step> {
    if let Some(first) = steps.first_mut()
        && let Some(name) = app.name_of_disk(&first.path)
    {
        first.name = name;
    }
    steps
}

fn steps_of(app: &App, panel: &Panel) -> Vec<Step> {
    let tab = panel.tab();
    let drives: Vec<PathBuf> = app
        .sidebar
        .volumes
        .iter()
        .map(|drive| drive.path.clone())
        .collect();
    let home = &app.engines.around.folders.home;
    match &tab.smart {
        Some(smart) => vec![Step {
            name: smart.name.clone(),
            path: tab.path.clone(),
        }],
        None => match app.begins_at(&tab.path) {
            Some((root, name)) => {
                let mut steps = steps(&tab.path, &root, &[], true);
                for step in &mut steps {
                    if let Some(before) = app.name_before(&step.path) {
                        step.name = before;
                    }
                }
                if let Some(first) = steps.first_mut() {
                    first.name = name;
                }
                steps
            }
            None => named(
                app,
                steps(&tab.path, home, &drives, app.settings.compact_paths),
            ),
        },
    }
}

/// The room between the edge of the box around a path and the path.
const WITHIN: f32 = 3.0;

/// The path of `panel` in `room` points: in the manner of Windows in the box of a field, which
/// takes all of the room.
pub(super) fn crumbs(app: &App, panel: &Panel, room: f32) -> El {
    let look = &app.look;
    if !app.settings.breadcrumbs && panel.tab().is_real() {
        return plain(app, panel, room);
    }
    if !look.is_windows() {
        return parted(app, panel, room);
    }
    let path = parted(app, panel, room - 2.0 * WITHIN);
    let field = rune::row()
        .key(format!("address/{}", panel.id))
        .size(room, style::HIGH)
        .px(WITHIN)
        .items_center();
    look.like_field(field, look.field_ground()).child(path)
}

/// The path of `panel` as folders to press.
fn parted(app: &App, panel: &Panel, room: f32) -> El {
    let (look, id, tab) = (&app.look, panel.id, panel.tab());
    let c = &look.colors;
    let steps = steps_of(app, panel);
    let mut widths: Vec<f32> = steps.iter().map(width).collect();
    // In the style of macOS each has its sign, as in Finder.
    let signs = if look.is_mac() { widths.len() } else { 1 };
    for wide in widths.iter_mut().take(signs) {
        *wide += SIGN;
    }
    // Where even the last one is cut, nothing stands before it.
    let is_tight = room < least(app, panel);
    let ribbon = ribbon(app, panel).filter(|_| room >= least(app, panel) + RIBBON);
    let after = REST + if ribbon.is_some() { RIBBON } else { 0.0 };
    let (has_first, from) = shown(&widths, room - after);
    let last = steps.len().saturating_sub(1);
    let mut row = rune::row()
        .key(format!("crumbs/{id}"))
        .w(room)
        .h(high(look))
        .items_center()
        .hover_group();
    let first_left_out = usize::from(has_first);
    let left_out = (from > first_left_out && !is_tight)
        .then(|| steps.get(from - 1))
        .flatten();
    for (at, step) in steps.iter().enumerate() {
        if at == from
            && let Some(step) = left_out
        {
            let dots = crumb(look, id, "…", None, step).label(format!("Go to {}", step.name));
            let first = steps.first().filter(|_| has_first);
            let before = first.map(|first| chevron(look, id, first, steps.get(1)));
            row = row.children(before).child(dots);
        }
        if at < from && !(at == 0 && has_first) {
            continue;
        }
        let before = at.checked_sub(1).filter(|_| at != from || !is_tight);
        if let Some(before) = before.and_then(|at| steps.get(at)) {
            row = row.child(chevron(look, id, before, Some(step)));
        }
        let sign = (at < signs).then(|| {
            let is_smart = tab.smart.is_some();
            let icon = if is_smart {
                app.icon_of(tab)
            } else {
                app.icon_of_path(&step.path)
            };
            let own = app.place_sign(&step.path, icon, SIDE);
            let ink = if at == last && !look.is_mac() {
                c.accent_text
            } else {
                c.quiet
            };
            own.filter(|_| !is_smart)
                .unwrap_or_else(|| rune::icon(icon, SIDE).color(ink))
        });
        let el = crumb(look, id, &step.name, sign, step);
        let el = files::lands(app, el, files::Target::Folder(step.path.clone()));
        row = row.child(if at == last {
            el.shrink().min_w(30.0)
        } else {
            el
        });
    }
    // The room after the path is where one presses to type another. Where there is none, the
    // menu of a folder and the keys have it.
    let rest = rune::el()
        .key(format!("type-path/{id}"))
        .h(high(look))
        .grow(1.0)
        .min_w(REST)
        .label("Type a path")
        .cursor(if look.is_windows() {
            Cursor::Text
        } else {
            Cursor::Default
        })
        .on_press(move |app: &mut App, _: &mut Tx| app.go_on_from_here(id));
    let rest = (!is_tight).then_some(rest);
    // In a box it is at the end, where it stays when the path is another.
    if look.is_windows() {
        row.children(rest).children(ribbon)
    } else {
        row.children(ribbon).children(rest)
    }
}

/// The ribbon that adds the folder of `panel` to the bookmarks and takes it away again. Where the
/// folder is none yet it is seen while the pointer is on the path; one that is in the sidebar
/// already is not offered.
fn ribbon(app: &App, panel: &Panel) -> Option<El> {
    let tab = panel.tab();
    let has_place = app.sidebar.places.iter().any(|it| it.path == tab.path);
    let is_on = app.saved.bookmarks.contains(&tab.path);
    if !tab.is_real() || has_place && !is_on {
        return None;
    }
    let (icon, label) = if is_on {
        (&icons::BOOKMARK_FILLED, "Remove Bookmark")
    } else {
        (&icons::BOOKMARK, "Add Bookmark")
    };
    let (folder, c) = (tab.path.clone(), &app.look.colors);
    let button = IconButton::new(&app.look, format!("ribbon/{}", panel.id), icon, label)
        .size(24.0)
        .ink(if is_on { c.accent_text } else { c.quiet })
        .on_press(move |app: &mut App, _: &mut Tx| app.flip_bookmarks(vec![folder.clone()]))
        .el()
        .ml(2.0);
    Some(if is_on {
        button
    } else {
        button.group_opacity(0.0, 1.0)
    })
}

/// The path as it is written, for those who would rather read it.
fn plain(app: &App, panel: &Panel, room: f32) -> El {
    let (look, id, path) = (&app.look, panel.id, &panel.tab().path);
    let words = if app.settings.compact_paths || app.bin_at(path).is_some() {
        app.short(path)
    } else {
        names::shown(path)
    };
    let text = line(words.clone(), style::TEXT, look.colors.ink).truncate_head();
    let row = rune::row()
        .key(format!("crumb/{}", path.display()))
        .w(room)
        .h(high(look))
        .px(7.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .label(format!("Type a path. This is {words}"))
        .child(text.shrink());
    let own = path.clone();
    let row = if look.is_windows() {
        look.answers(
            look.like_field(row, look.field_ground()),
            Some(look.field_ground()),
        )
    } else {
        look.answers(row, None)
    };
    row.on_press(move |app: &mut App, _: &mut Tx| app.go_on_from_here(id))
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.crumb_menu(id, own.clone(), tx);
        })
}

/// Between two steps, and a way to all that is in the first. `next` is the one the path goes to.
fn chevron(look: &Look, panel: u64, step: &Step, next: Option<&Step>) -> El {
    let key = format!("below/{panel}/{}", step.path.display());
    let (hook, folder) = (key.clone(), step.path.clone());
    let next = next.map(|step| step.path.clone());
    let button = rune::row()
        .key(key)
        // A finger's worth, over the empty ends of the steps beside it.
        .size(24.0, 24.0)
        .mx(-5.0)
        .center()
        .radius(look.corner(4.0))
        .role("button")
        .label(format!("What is in {}", step.name))
        .child(rune::icon(&icons::CHEVRON_RIGHT, 12.0).color(look.colors.faint));
    look.answers(button, None)
        .focusable(false)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.look_below(panel, hook.clone(), &folder, next.clone());
        })
}

fn crumb(look: &Look, panel: u64, name: &str, sign: Option<El>, step: &Step) -> El {
    let c = &look.colors;
    let ([high, around, gap], font, ink) = match look.style {
        Style::Own => ([26.0, 7.0, 6.0], look.label(), c.ink),
        Style::Windows => ([24.0, 8.0, 6.0], look.label(), c.ink),
        Style::Mac => ([24.0, 5.0, 5.0], super::MAC_SMALL, c.quiet),
    };
    let to = step.path.clone();
    let (aside, own) = (to.clone(), to.clone());
    let row = rune::row()
        .key(format!("crumb/{}", step.path.display()))
        .h(high)
        .px(around)
        .gap(gap)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("link")
        .label(format!("Go to {name}"))
        .children(sign)
        .child(
            line(name, font, ink)
                .truncate_middle()
                .shrink()
                .min_w(0.0)
                .max_w(NAME),
        );
    // One that is cut to its sign can still be hit.
    let row = if look.is_mac() { row.min_w(24.0) } else { row };
    look.answers(row, None)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.go_as(panel, Moment::new(to.clone()), How::Here);
        })
        .on_middle_press(move |app: &mut App, _: &mut Tx| {
            app.new_tab(panel, Moment::new(aside.clone()), false);
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.crumb_menu(panel, own.clone(), tx);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(path: &str) -> Vec<String> {
        let drives = ["/".into(), "/media/stick".into()];
        let steps = steps(Path::new(path), Path::new("/home/ada"), &drives, true);
        steps.into_iter().map(|step| step.name).collect()
    }

    #[test]
    fn a_path_begins_at_home_or_at_its_drive() {
        assert_eq!(names("/home/ada"), ["Home"]);
        assert_eq!(names("/home/ada/Music/Bach"), ["Home", "Music", "Bach"]);
        assert_eq!(names("/media/stick/a"), ["stick", "a"]);
        assert_eq!(names("/etc/ssh").len(), 3);
        assert_eq!(names(place::COMPUTER), ["Computer"]);
        let whole = steps(Path::new("/home/ada/a"), Path::new("/home/ada"), &[], false);
        assert_eq!(
            whole.len(),
            4,
            "from the top when paths are not to be short"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_and_a_share_are_below_the_computer() {
        assert_eq!(names(r"D:\films\old"), ["Computer", "D:", "films", "old"]);
        assert_eq!(names(r"\\nas\media\a"), ["Computer", r"\\nas\media", "a"]);
    }

    #[test]
    fn folders_in_the_middle_give_way() {
        let widths = [60.0, 80.0, 80.0, 80.0, 80.0];
        assert_eq!(shown(&widths, 400.0), (true, 1));
        assert_eq!(shown(&widths, 270.0), (true, 3));
        assert_eq!(
            shown(&widths, 120.0),
            (false, 4),
            "the place itself is always there"
        );
        assert_eq!(shown(&widths, 10.0), (false, 4));
        assert_eq!(shown(&[60.0], 10.0), (false, 0));
        assert_eq!(shown(&[], 10.0), (true, 1));
    }
}
