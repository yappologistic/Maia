//! What the lists of changed files and the bars above a change are made of.

use std::path::Path;

use maia_base::names::shown;
use maia_base::say;
use maia_fs::kind::Kind;
use maia_git::changed::{BLOCKS, Change, ChangedFile, Lines};
use maia_ui::{IconButton, Look, chevron, icons, line, style};
use rune::El;

use super::marks::sign_of_change;
use crate::app::App;
use crate::files::name_of;
use crate::panels::Id;
use crate::signs;

/// The height of a file's row.
pub const HIGH: f32 = 30.0;
/// A name this short is whole; a longer one gives way after its folder has.
const SHORT: usize = 14;

/// How changes are drawn: side by side, and with long lines going on below.
pub fn ways(
    look: &Look,
    id: Id,
    is_side: bool,
    wraps: bool,
    wrap: impl Fn(&mut App) + 'static,
) -> [El; 2] {
    let button = |key, icon, words| IconButton::new(look, format!("git/{id}/{key}"), icon, words);
    let side = button("side", &icons::COLUMNS_2, "Side by Side")
        .on(is_side)
        .on_press(|app: &mut App| app.toggle_diff_side());
    let wrap = button("wrap", &icons::WRAP_TEXT, "Wrap Long Lines")
        .on(wraps)
        .on_press(wrap);
    [side.el(), wrap.el()]
}

/// The heading of something that folds.
pub fn fold_row(look: &Look, key: String, words: &str, folded: bool) -> El {
    let c = &look.colors;
    let row = rune::row()
        .key(key)
        .w_full()
        .h(HIGH)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .expanded(!folded)
        .label(words.to_owned())
        .child(rune::icon(chevron(!folded), 14.0).color(c.quiet))
        .child(
            line(words.to_owned(), style::LABEL, c.ink)
                .shrink()
                .min_w(0.0),
        );
    look.answers(row, None)
}

/// `row` as one of a list that the arrow keys go through: `is_at` when they are there, in a panel
/// that `has_keys` or not.
pub fn option(look: &Look, row: El, is_at: bool, has_keys: bool) -> El {
    let c = &look.colors;
    let row = row
        .role("option")
        .a11y_selected(is_at)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring();
    if look.is_mac() {
        // A list of macOS says nothing of the pointer, and where it is at also without the keyboard.
        let ground = look.in_mac_row(is_at, has_keys).colors.selected;
        return if is_at { row.fill(ground) } else { row };
    }
    match (is_at, has_keys) {
        (true, true) => row.fill(c.selected),
        (true, false) => row.fill(c.hover),
        _ => row.hover_fill(c.hover),
    }
}

/// The sign of the file at `path`, by its name.
pub fn kind(look: &Look, path: &Path) -> El {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let sign = signs::of_kind(Kind::of(name, false, false));
    rune::icon(sign.icon, 16.0).color(sign.color(look))
}

/// "M" on a ground of its colour, and what it means.
pub fn letter(look: &Look, change: Change, told: &str) -> El {
    const TINT: f32 = 0.13;
    let sign = sign_of_change(look, change);
    let (ground, ink) = look.own_tint(sign.color, TINT);
    let badge = rune::row()
        .size(18.0, 18.0)
        .center()
        .radius(look.corner(style::TINY))
        .fill(ground)
        .role("img")
        .child(line(sign.letter, style::HEAD, ink).a11y_hidden());
    look.told(badge, told, &[])
}

/// The name of a changed file, what it was called, and the folder it is in.
pub fn file_name(look: &Look, file: &ChangedFile, with_folder: bool, width: f32) -> El {
    let c = &look.colors;
    let now = line(name_of(&file.path), style::TEXT, c.ink).truncate_middle();
    let now = if file.change == Change::Deleted {
        now.strike(0, name_of(&file.path).len(), None)
            .color(c.quiet)
    } else {
        now
    };
    let now = if name_of(&file.path).chars().count() <= SHORT {
        now
    } else {
        now.shrink().min_w(48.0)
    };
    let was = file.from.as_deref().map(name_of);
    let was = was.filter(|was| *was != name_of(&file.path));
    let was = was.map(|was| {
        let was = line(was, style::TEXT, c.quiet).truncate_middle();
        [
            was.shrink().min_w(24.0),
            line("\u{2192}", style::TEXT, c.quiet),
        ]
    });
    let has_folder = with_folder && width >= 360.0;
    rune::row()
        .gap(6.0)
        .items_center()
        .shrink()
        .min_w(48.0)
        .children(was.into_iter().flatten())
        .child(now)
        .children(has_folder.then(|| folder_of(look, &file.path)).flatten())
}

/// The folder in the repository that the file at `path` is in, unless that is the first one.
pub fn folder_of(look: &Look, path: &Path) -> Option<El> {
    let folder = path.parent().filter(|it| !it.as_os_str().is_empty())?;
    let folder = line(shown(folder), style::META, look.colors.quiet);
    Some(folder.truncate_head().shrink().min_w(0.0))
}

/// "+20" and "−7". A side without lines is not said.
pub fn counts(look: &Look, lines: Lines) -> Vec<El> {
    let c = &look.colors;
    let side = |many: u32, sign: &str, color| {
        let words = format!("{sign}{}", say::number(u64::from(many)));
        let words = rune::text(words).font(style::META).color(color);
        // The name beside it gives way first.
        (many > 0).then(|| words.nowrap())
    };
    let added = side(lines.added, "+", c.good);
    let removed = side(lines.removed, "\u{2212}", c.danger);
    added.into_iter().chain(removed).collect()
}

/// A file for those who hear it: its path, what became of it, and how many lines changed.
pub fn in_words(file: &ChangedFile) -> String {
    let mut words = format!("{}, {}", file.shown(), file.explained());
    let lines = file.lines.unwrap_or_default();
    for (many, what) in [(lines.added, "added"), (lines.removed, "removed")] {
        if many > 0 {
            words = format!("{words}, {} {what}", say::number(u64::from(many)));
        }
    }
    words
}

/// Five small blocks that say how much of a change was added and removed.
pub fn blocks(look: &Look, lines: Lines) -> El {
    let c = &look.colors;
    let (added, removed) = lines.blocks();
    let block = |at: u8| {
        let color = if at < added {
            c.good
        } else if at < added + removed {
            c.danger
        } else {
            c.line
        };
        rune::el()
            .size(7.0, 7.0)
            .radius(look.corner(1.5))
            .fill(color)
    };
    rune::row()
        .gap(2.0)
        .items_center()
        .a11y_hidden()
        .children((0..BLOCKS).map(block))
}
