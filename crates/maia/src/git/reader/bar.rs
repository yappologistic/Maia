//! The bar above a reader: the way back, what is shown, and how.

use maia_ui::{IconButton, Look, icons, line, style};
use rune::{El, Tx};

use super::rows::{counts, file_name, letter};
use super::{About, Reader};
use crate::app::App;
use crate::git::naming::short;
use crate::git::page::reader_mut;
use crate::panels::Id;

/// The height of the bar.
pub const BAR: f32 = 44.0;

/// What is around the reader.
#[derive(Clone, Copy)]
pub struct Around {
    /// It is there in place of the list, or of a comparison.
    pub has_back: bool,
    /// Whether there is a commit after this one in the list, and one before it.
    pub ways: [bool; 2],
}

impl Reader {
    /// The bar, `width` points wide.
    pub fn bar(&self, app: &App, id: Id, around: Around, width: f32) -> El {
        let look = &app.look;
        let bar = rune::row()
            .w(width)
            .h(BAR)
            .pl(12.0)
            .pr(12.0)
            .gap(4.0)
            .items_center();
        if let Some(as_of) = &self.as_of {
            return as_of.bar(app, id, bar);
        }
        if let Some(file) = self.large {
            return self.large_bar(app, id, file, bar, width);
        }
        let back = around.has_back.then(|| back(look, id));
        let bar = bar.children(back);
        let more = |bar: El, words: &str| {
            bar.child(
                IconButton::new(look, format!("git/{id}/more"), &icons::ELLIPSIS, words)
                    .on_press(move |app: &mut App, tx: &mut Tx| app.shown_commit_menu(id, tx))
                    .el(),
            )
        };
        match &self.about {
            About::One(told) => {
                let [newer, older] = around.ways;
                let bar = bar
                    .child(copied_hash(look, id, &told.hash))
                    .child(rune::el().grow(1.0))
                    .child(way(look, id, true, newer))
                    .child(way(look, id, false, older));
                more(bar, "More for This Commit")
            }
            About::Two(_) => {
                let title = line("Comparison", style::SECTION, look.colors.ink).px(8.0);
                bar.child(title).child(rune::el().grow(1.0)).child(
                    IconButton::new(
                        look,
                        format!("git/{id}/two/close"),
                        &icons::X,
                        "Close the Comparison",
                    )
                    .on_press(move |app: &mut App, tx: &mut Tx| app.reader_back(id, tx))
                    .el(),
                )
            }
        }
    }

    fn large_bar(&self, app: &App, id: Id, at: usize, bar: El, width: f32) -> El {
        let look = &app.look;
        let Some(file) = self.file(at) else {
            return bar.child(back(look, id));
        };
        let step = |by: isize, icon, words: &str, key: &str| {
            let to = self.neighbour(by);
            IconButton::new(look, format!("git/{id}/step/{by}"), icon, words)
                .keys(vec![key.to_owned()])
                .off(to.is_none())
                .on_press(move |app: &mut App| {
                    if let Some(reader) = reader_mut(app, id) {
                        reader.show_large(to);
                    }
                })
                .el()
        };
        let has_room = width >= 380.0;
        bar.child(back(look, id))
            .child(letter(look, file.change, &file.explained()))
            .child(file_name(look, file, has_room, (width - 260.0).max(72.0)).pl(6.0))
            .child(rune::el().grow(1.0))
            .children(
                file.lines
                    .filter(|_| has_room)
                    .map(|lines| rune::row().gap(6.0).px(8.0).children(counts(look, lines))),
            )
            .child(step(-1, &icons::CHEVRON_UP, "Previous File", "["))
            .child(step(1, &icons::CHEVRON_DOWN, "Next File", "]"))
            .children(
                has_room
                    .then(|| self.way_buttons(app, id))
                    .into_iter()
                    .flatten(),
            )
    }

    /// How changes are drawn: side by side, and with long lines going on below.
    pub(super) fn way_buttons(&self, app: &App, id: Id) -> [El; 2] {
        let look = &app.look;
        let side = IconButton::new(
            look,
            format!("git/{id}/side"),
            &icons::COLUMNS_2,
            "Side by Side",
        )
        .on(self.is_side)
        .on_press(|app: &mut App| app.toggle_diff_side())
        .el();
        let wrap = IconButton::new(
            look,
            format!("git/{id}/wrap"),
            &icons::WRAP_TEXT,
            "Wrap Long Lines",
        )
        .on(self.wraps)
        .on_press(move |app: &mut App| {
            if let Some(reader) = reader_mut(app, id) {
                reader.wrap();
            }
        })
        .el();
        [side, wrap]
    }
}

/// Back to what was there before.
pub(super) fn back(look: &Look, id: Id) -> El {
    IconButton::new(look, format!("git/{id}/back"), &icons::ARROW_LEFT, "Back")
        .keys(vec!["Esc".into()])
        .on_press(move |app: &mut App, tx: &mut Tx| app.reader_back(id, tx))
        .el()
}

fn way(look: &Look, id: Id, is_newer: bool, is_there: bool) -> El {
    let (icon, words, by) = if is_newer {
        (&icons::CHEVRON_UP, "Newer Commit", -1)
    } else {
        (&icons::CHEVRON_DOWN, "Older Commit", 1)
    };
    IconButton::new(look, format!("git/{id}/way/{by}"), icon, words)
        .off(!is_there)
        .on_press(move |app: &mut App, tx: &mut Tx| app.step_commit(id, by, tx))
        .el()
}

/// The short name of a commit. A press copies the whole.
fn copied_hash(look: &Look, id: Id, hash: &str) -> El {
    let whole = hash.to_owned();
    let c = &look.colors;
    let chip = rune::row()
        .key(format!("git/{id}/hash"))
        .h(26.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .child(line(short(hash).to_owned(), style::CODE, c.ink))
        .child(rune::icon(&icons::COPY, 13.0).color(c.quiet));
    let chip = look
        .told(chip, "Copy the Whole Hash", &[])
        .label(format!("{}, copy the whole hash", short(hash)));
    look.answers(chip, None)
        .on_press(move |app: &mut App, tx: &mut Tx| app.copy_hash(&whole, tx))
}

impl App {
    /// Puts the name of a commit in the clipboard.
    pub(in crate::git) fn copy_hash(&mut self, hash: &str, tx: &mut Tx) {
        tx.copy(hash.to_owned());
        self.notices.say(format!("Copied {}", short(hash)));
    }

    /// Shows every change side by side, or in one column, from now on.
    pub(in crate::git) fn toggle_diff_side(&mut self) {
        self.settings.diff_side = !self.settings.diff_side;
        self.keep_settings();
    }
}
