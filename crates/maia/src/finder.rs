//! A field over the window with a list under it that what is typed narrows down: commands, places,
//! tabs, themes. What is in the list is up to a [`Finds`]; how it is typed in, moved through,
//! drawn and closed is the same everywhere.

use std::borrow::Cow;
use std::ops::Range;

use maia_ui::{
    Finder as Sheet, Inks, TextField, chevron, hairline, hint, icons, line, style, words,
};
use rune::{Align, Cx, El, GrowthSpec, Icon, Key, KeyEvent, Mods, ScrollSpec, Side, TextEdit, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::find::rows;
use crate::input::pointed;
use crate::panels::Id;
use crate::popup::hung;
use crate::tab::Moment;

/// The height of a row and of a heading over some.
pub const ROW: f32 = 34.0;
pub const HEAD: f32 = 30.0;
/// Around the rows.
const EDGE: f32 = 6.0;
/// Higher than any window.
const ENDLESS: f32 = 4000.0;
/// Rows Page Up and Page Down go by.
const PAGE: usize = 8;
/// Under this a window has no room for what stands at the side.
const NARROW: f32 = 560.0;
/// The height of a list with nothing in it, and the most one that hangs from something can have.
const NONE: f32 = 96.0;
const HANGING: f32 = 380.0;

/// Where to go to what was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Here.
    Here,
    /// In a tab of its own.
    Aside,
    /// In a tab of its own that is not gone to, with the finder still open.
    Behind,
}

impl How {
    /// What the keys that are held with Return or a press say.
    pub fn of(mods: Mods) -> Self {
        if mods.cmd { Self::Aside } else { Self::Here }
    }
}

/// How a row is shown.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    /// What is typed in the field.
    pub typed: &'a str,
    /// Whether Return chooses it.
    pub marked: bool,
    /// The colours on its ground.
    pub inks: Inks,
}

/// What a row shows, from the left, and what it is called.
pub struct Row {
    /// For screen readers.
    pub label: String,
    /// What is in it.
    pub parts: Vec<El>,
    /// Whether what is under a heading is shown, for one that folds it.
    pub open: Option<bool>,
    /// Whether it is checked, for one that can be.
    pub checked: Option<bool>,
}

impl Row {
    /// A row with `parts`.
    pub fn new(label: impl Into<String>, parts: Vec<El>) -> Self {
        Self {
            label: label.into(),
            parts,
            open: None,
            checked: None,
        }
    }
}

/// What a finder finds.
pub trait Finds: Sized + 'static {
    /// The key of its elements.
    const KEY: &'static str;
    /// How wide it is.
    const WIDTH: f32 = 640.0;
    /// How high the list is whatever is in it, for one with something beside it.
    const HEIGHT: Option<f32> = None;
    /// Whether one types to find in it. Else keys go to the kind, and `lead` stands there.
    const TYPES: bool = true;

    /// How high the one at `at` is.
    fn high(&self, at: usize) -> f32 {
        if self.is_row(at) { ROW } else { HEAD }
    }

    /// What is typed in the field.
    fn label(&self) -> String;

    /// What the field says while nothing is typed.
    fn hint(&self, _: &App) -> String {
        self.label()
    }

    /// What it is for, over the field, when the field does not say it.
    fn title(&self) -> Option<String> {
        None
    }

    /// What to do, where nothing is typed.
    fn lead(&self, _: &App) -> String {
        String::new()
    }

    /// The element it hangs from. Else it is in the middle of the window.
    fn under(&self) -> Option<&str> {
        None
    }

    /// The sign before the field.
    fn icon(&self) -> &'static Icon {
        &icons::SEARCH
    }

    /// Rows and headings.
    fn count(&self) -> usize;

    /// Whether the one at `at` can be chosen, and is no heading.
    fn is_row(&self, _at: usize) -> bool {
        true
    }

    /// A name for the one at `at` that no other has.
    fn id(&self, at: usize) -> String;

    /// The one at `at`.
    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row;

    /// Takes in what is typed now. The first row is marked then.
    fn typed(&mut self, app: &mut App, text: &str);

    /// Does what the one at `at` is for. A heading can be pressed as well.
    fn choose(&mut self, app: &mut App, at: usize, how: How, tx: &mut Tx) -> News;

    /// A key before the list and the field get it; `at` is what is marked.
    fn key(&mut self, _: &mut App, _: Option<usize>, _: &KeyEvent, _: &mut Tx) -> News {
        News::None
    }

    /// Takes in what came in the background.
    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        News::None
    }

    /// Whether what is listed answers something typed before, or is only on its way.
    fn waits(&self) -> bool {
        false
    }

    /// What is typed is to become this.
    fn retype(&mut self) -> Option<String> {
        None
    }

    /// Hears what rows are on the screen.
    fn seen(&mut self, _: Range<usize>) {}

    /// The row to mark after that, or once more has come in, where it is neither the first nor the
    /// one that someone went to.
    fn settled(&mut self) -> Option<usize> {
        None
    }

    /// What stands in place of the list when there is nothing in it.
    fn nothing(&self, app: &App) -> El;

    /// What stands at the left of the list, `wide` where there is room for words.
    fn side(&self, _: &App, _wide: bool) -> Option<El> {
        None
    }

    /// What stands at the right of the field.
    fn end(&self, _: &App) -> Vec<El> {
        Vec::new()
    }

    /// What stands under the list while the one at `at` is marked.
    fn note(&self, _: &App, _: Option<usize>) -> Option<El> {
        None
    }

    /// Buttons at the foot.
    fn deeds(&self, _: &App) -> Vec<El> {
        Vec::new()
    }

    /// The keys that do something here and what they do.
    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![("Enter", "Open"), ("Esc", "Close")]
    }

    /// What stands at the left of those, about what is marked, and whether it says what went
    /// wrong.
    fn about(&self, _: &App, _at: Option<usize>) -> (String, bool) {
        (String::new(), false)
    }
}

/// The field, what is typed in it and what is marked.
pub struct Finder<T> {
    /// What it finds.
    pub kind: T,
    edit: TextEdit,
    at: usize,
    /// Someone went to the row that is marked: it stays the one while others come in. The first
    /// one is marked until then.
    gone_to: bool,
}

impl<T: Finds> Finder<T> {
    /// A finder of `kind`, with nothing typed.
    pub fn new(kind: T, app: &mut App) -> Self {
        Self::with(kind, "", app)
    }

    /// The same, with `text` typed.
    pub fn with(mut kind: T, text: &str, app: &mut App) -> Self {
        kind.typed(app, text);
        let mut finder = Self {
            kind,
            edit: TextEdit::new(text),
            at: 0,
            gone_to: false,
        };
        finder.settle();
        finder
    }

    /// The same with all that is typed chosen, so that typing takes its place.
    pub fn all_chosen(mut self) -> Self {
        (self.edit.anchor, self.edit.focus) = (0, self.edit.text.len());
        self
    }

    /// The key of its field.
    pub fn field() -> String {
        format!("{}/field", T::KEY)
    }

    /// What is typed.
    pub fn text(&self) -> &str {
        &self.edit.text
    }

    /// What Return would choose.
    pub fn marked(&self) -> Option<usize> {
        (self.at < self.kind.count() && self.kind.is_row(self.at)).then_some(self.at)
    }

    /// Marks the one at `at`, or the next below it that can be.
    fn mark(&mut self, at: usize) {
        (self.at, self.gone_to) = (at, true);
        self.settle();
    }

    /// Marks the first row, or the one that the kind says is meant now.
    pub fn begin(&mut self) {
        (self.at, self.gone_to) = (0, false);
        self.settle();
        self.find_again();
    }

    /// Types `text` in place of what is there.
    pub fn retype(&mut self, text: &str, app: &mut App) {
        self.edit = TextEdit::new(text);
        self.look(app);
    }

    fn look(&mut self, app: &mut App) {
        let text = self.edit.text.clone();
        self.kind.typed(app, &text);
        (self.at, self.gone_to) = (0, false);
        self.settle();
    }

    /// Goes on to what can be marked, from where the mark is.
    fn settle(&mut self) {
        let count = self.kind.count();
        let from = self.at.min(count.saturating_sub(1));
        let below = (from..count).find(|at| self.kind.is_row(*at));
        let found = below.or_else(|| (0..from).rev().find(|at| self.kind.is_row(*at)));
        self.at = found.unwrap_or(0);
    }

    /// Moves the mark by `by` rows; one step past an end comes in at the other.
    fn step(&mut self, down: bool, by: usize) {
        let count = self.kind.count();
        let is_row = |at: &usize| self.kind.is_row(*at);
        let ahead: Vec<usize> = if down {
            (self.at + 1..count).filter(is_row).take(by).collect()
        } else {
            (0..self.at.min(count))
                .rev()
                .filter(is_row)
                .take(by)
                .collect()
        };
        let over = || match (by, down) {
            (1, true) => (0..count).find(is_row),
            (1, false) => (0..count).rev().find(is_row),
            _ => None,
        };
        if let Some(at) = ahead.last().copied().or_else(over) {
            (self.at, self.gone_to) = (at, true);
        }
    }

    fn list(&self, app: &App) -> El {
        let count = self.kind.count();
        if count == 0 {
            return rune::col()
                .h_full()
                .grow(1.0)
                .min_w(0.0)
                .center()
                .child(self.kind.nothing(app));
        }
        let marked = self.marked().map(|at| Self::key_of(&self.kind.id(at)));
        let rows = rune::col()
            .key(format!("{}/rows", T::KEY))
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                ROW,
                |app: &App, at| {
                    let finder = app.dialog_ref::<Self>();
                    Cow::Owned(finder.map_or_else(
                        || at.to_string(),
                        |finder| Self::key_of(&finder.kind.id(at)),
                    ))
                },
                |app: &App, at| match app.dialog_ref::<Self>() {
                    Some(finder) if at < finder.kind.count() => app.seek(finder.row(app, at)),
                    _ => rune::el(),
                },
            )
            .virtual_row_heights(|app: &App, at| {
                app.dialog_ref::<Self>().map(|finder| finder.high(at))
            })
            .on_visible_rows(|app: &mut App, rows| {
                app.in_dialog(|finder: &mut Self, _| {
                    finder.kind.seen(rows);
                    News::None
                });
                false
            })
            .reveal_selected(true)
            .virtual_selected_row(marked.as_deref());
        let list = rune::col()
            .key(format!("{}/list", T::KEY))
            .role("listbox")
            .label(self.kind.label())
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .shrink()
            .padding(EDGE)
            .scroll(ScrollSpec::default())
            .scroll_margin(EDGE)
            .child(rows);
        match marked {
            // Without a field the list has the keyboard.
            Some(marked) if !T::TYPES => list
                .focusable(true)
                .autofocus()
                .no_focus_ring()
                .active_descendant(marked),
            _ => list,
        }
    }

    fn high(&self, at: usize) -> f32 {
        self.kind.high(at)
    }

    /// The field to type in.
    fn typing(&self, app: &App, large: bool) -> El {
        let look = &app.look;
        let mut field = TextField::new(look, Self::field(), &self.edit, self.kind.label())
            .hint(self.kind.hint(app))
            .icon(self.kind.icon())
            .bare()
            .first()
            .end(self.kind.end(app));
        if large {
            field = field.large();
        }
        if let Some(at) = self.marked() {
            field = field.follows(Self::key_of(&self.kind.id(at)));
        }
        field.el(
            |app: &mut App| app.field_in(|it: &mut Self| &mut it.edit),
            |app: &mut App, _: &mut Tx| {
                app.in_dialog(|it: &mut Self, app| {
                    it.look(app);
                    News::Some
                });
            },
            |_: &mut App, _: &mut Tx| {},
        )
    }

    /// The same as a small list, for a window that stays as bright as before.
    fn hanging(app: &App, label: String, lead: El, list: El) -> El {
        let look = &app.look;
        let lead = rune::row()
            .w_full()
            .h(38.0)
            .px(12.0)
            .items_center()
            .child(lead.grow(1.0));
        let panel = rune::col()
            .key(T::KEY)
            .w(T::WIDTH)
            .max_w_full()
            .max_h(HANGING)
            .role("dialog")
            .label(label)
            .modal_tx(true, |app: &mut App, _: &mut Tx| app.close_dialog())
            .child(lead)
            .child(hairline(look))
            .child(list);
        look.float(panel, style::SHEET).clip_soft(0.0)
    }

    fn key_of(id: &str) -> String {
        format!("{}/row/{id}", T::KEY)
    }

    fn row(&self, app: &App, at: usize) -> El {
        let look = &app.look;
        let marked = self.marked() == Some(at);
        // What is found first is marked quietly in Spotlight, as in no list of macOS that has the
        // keyboard: that is in the field.
        let on_row = look.in_found_row(marked);
        let shown = Shown {
            typed: &self.edit.text,
            marked,
            inks: on_row.colors.inks(marked),
        };
        let Row {
            label,
            parts,
            open,
            checked,
        } = self.kind.row(app, at, shown);
        let id = self.kind.id(at);
        let (key, press, behind) = (Self::key_of(&id), id.clone(), id);
        let row = if self.kind.is_row(at) {
            let row = rows::row(&on_row, self.high(at), marked)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    Self::press(app, &press, How::of(tx.mods()), tx);
                })
                .on_middle_press(move |app: &mut App, tx: &mut Tx| {
                    Self::press(app, &behind, How::Behind, tx);
                });
            match checked {
                Some(on) => row.role("checkbox").checked(on),
                None => row,
            }
        } else {
            let row = rune::row()
                .w_full()
                .h(self.high(at))
                .px(10.0)
                .gap(10.0)
                .items_center()
                .radius(look.corner(style::CONTROL));
            match open {
                Some(open) => look
                    .answers(row.role("button").expanded(open), None)
                    .on_press(move |app: &mut App, tx: &mut Tx| {
                        Self::press(app, &press, How::Here, tx);
                    }),
                None => row.role("presentation"),
            }
        };
        row.key(key)
            .label(label)
            .hover_group()
            .preserve_focus_on_press(true)
            .children(parts)
    }

    /// The row called `id` was pressed: it is looked for again, since rows move while a list is
    /// still coming in.
    pub fn press(app: &mut App, id: &str, how: How, tx: &mut Tx) {
        app.in_dialog(|finder: &mut Self, app| {
            let at = (0..finder.kind.count()).find(|at| finder.kind.id(*at) == id);
            let Some(at) = at else { return News::Some };
            if finder.kind.is_row(at) {
                (finder.at, finder.gone_to) = (at, true);
            }
            finder.work(app, |kind, app| kind.choose(app, at, how, tx))
        });
    }

    fn find_again(&mut self) {
        if let Some(at) = self.kind.settled() {
            self.mark(at);
        }
    }

    /// Lets the kind `work`. The row that someone went to stays marked, wherever it is then.
    pub fn work(&mut self, app: &mut App, work: impl FnOnce(&mut T, &mut App) -> News) -> News {
        let marked = self.marked().filter(|_| self.gone_to);
        let marked = marked.map(|at| self.kind.id(at));
        let news = work(&mut self.kind, app);
        if let Some(text) = self.kind.retype() {
            self.retype(&text, app);
            self.find_again();
            return News::Some;
        }
        if news == News::Some {
            let mut rows = 0..self.kind.count();
            if let Some(at) = marked.and_then(|id| rows.find(|at| self.kind.id(*at) == id)) {
                self.at = at;
            } else if !self.gone_to {
                self.at = 0;
            }
            self.settle();
        }
        news
    }
}

impl<T: Finds> Dialog for Finder<T> {
    fn typed(&mut self, app: &mut App, letter: &str, tx: &mut Tx) -> bool {
        if T::TYPES {
            self.edit.insert(letter);
            self.look(app);
            tx.focus(Self::field(), false);
        }
        T::TYPES
    }

    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let wide = cx.window_size().0;
        let hangs = self.kind.under();
        let lead = if T::TYPES {
            self.typing(app, hangs.is_none())
        } else {
            line(self.kind.lead(app), style::TEXT, look.colors.quiet)
                .truncate_middle()
                .shrink()
        };
        let count = self.kind.count();
        let rows = whole((0..count).map(|at| self.high(at)));
        let middle = rune::row()
            .w_full()
            .grow(1.0)
            .flex_basis(if count > 0 { rows + EDGE * 2.0 } else { NONE })
            .shrink()
            .min_h(0.0)
            // Heard only within what is modal.
            .on_any_press(pointed)
            .children(self.kind.side(app, wide >= NARROW))
            .child(self.list(app));
        if let Some(hook) = hangs {
            let panel = Self::hanging(app, self.kind.label(), lead, middle);
            return rune::col()
                .key(format!("{}/layer", T::KEY))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .child(hung(cx, panel, hook, Side::Bottom));
        }
        let (about, wrong) = self.kind.about(app, self.marked());
        let ink = if wrong {
            look.colors.danger
        } else {
            look.colors.quiet
        };
        let about = line(about, style::META, ink)
            .role("status")
            .grow(1.0)
            .shrink()
            .min_w(0.0);
        let keys = self.kind.keys().into_iter().map(|(keys, does)| {
            let caps: Vec<&str> = keys.split('+').collect();
            hint(look, &caps, does)
        });
        let title = self.kind.title();
        let name = title.clone().unwrap_or_else(|| self.kind.label());
        let sheet = Sheet::new(look, T::KEY, name, lead)
            .width(T::WIDTH)
            .title(title)
            .body([middle])
            .body(self.kind.note(app, self.marked()))
            .foot([about])
            .foot(self.kind.deeds(app))
            .foot(keys.take(if wide < NARROW { 2 } else { usize::MAX }));
        let sheet = match T::HEIGHT {
            Some(points) => sheet.always(points),
            None => sheet,
        };
        sheet.el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let marked = self.marked();
        let news = self.work(app, |kind, app| kind.key(app, marked, event, tx));
        if news != News::None {
            return news;
        }
        let mods = event.mods;
        match &event.key {
            Key::Down if !mods.alt => self.step(true, 1),
            Key::Up if !mods.alt => self.step(false, 1),
            Key::PageDown if !mods.cmd => self.step(true, PAGE),
            Key::PageUp if !mods.cmd => self.step(false, PAGE),
            Key::Enter if rows::is_return(event, tx) => {
                let Some(at) = self.marked() else {
                    return News::Some;
                };
                return self.work(app, |kind, app| kind.choose(app, at, How::of(mods), tx));
            }
            _ => return News::None,
        }
        News::Some
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        self.work(app, |kind, app| kind.poll(app, tx))
    }

    fn waits(&self, event: &KeyEvent, tx: &Tx) -> bool {
        self.kind.waits() && rows::is_return(event, tx)
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.kind.waits()
    }
}

impl App {
    /// Goes `to` a place in the panel `id`, for a finder that found it.
    pub fn go_as(&mut self, id: Id, to: Moment, how: How) -> News {
        match how {
            How::Here => {
                if self.picking.is_some() {
                    // The button answers from the panel in front.
                    self.panels.focus(id);
                }
                self.go(id, to);
            }
            How::Aside | How::Behind => self.new_tab(id, to, how == How::Aside),
        }
        if how == How::Behind {
            News::Some
        } else {
            News::Close
        }
    }
}

/// The height of a list whose rows are as high as these, for a sheet to be as high as it. Those
/// that no window has room for are not added up.
pub fn whole(rows: impl Iterator<Item = f32>) -> f32 {
    let mut high = 0.0;
    for row in rows {
        high += row;
        if high > ENDLESS {
            break;
        }
    }
    high
}

/// A heading over some rows.
pub fn heading(app: &App, name: &str, count: usize) -> Row {
    let c = &app.look.colors;
    let parts = vec![
        line(name.to_owned(), style::HEAD, c.quiet).pt(8.0),
        line(count.to_string(), style::SMALL, c.quiet).pt(8.0),
    ];
    Row::new(name, parts)
}

/// A heading that folds what is under it.
pub fn folding(app: &App, name: &str, count: usize, open: bool) -> Row {
    let c = &app.look.colors;
    let parts = vec![
        rune::icon(chevron(open), 12.0).color(c.faint),
        line(name.to_owned(), style::HEAD, c.quiet).ml(-5.0),
        line(count.to_string(), style::SMALL, c.quiet).a11y_hidden(),
    ];
    Row {
        open: Some(open),
        ..Row::new(name, parts)
    }
}

/// What stands where nothing was found.
pub fn nothing(app: &App, what: &str) -> El {
    words(what, style::TEXT, app.look.colors.quiet)
        .px(24.0)
        .align(Align::Center)
}

#[cfg(test)]
mod tests;
