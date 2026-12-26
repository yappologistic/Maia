//! A field over the window with a list under it that what is typed narrows down: commands, places,
//! tabs, themes. What is in the list is up to a [`Finds`]; how it is typed in, moved through,
//! drawn and closed is the same everywhere.

use std::borrow::Cow;

use maia_ui::{TextField, hairline, icons, key_caps, line, style, words};
use rune::{Align, Cx, El, GrowthSpec, Icon, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News, edit_in};
use crate::palette::Typed;

/// The height of a row and of a heading over some.
pub const ROW: f32 = 34.0;
pub const HEAD: f32 = 30.0;
/// The field with the room around it.
const FIELD: f32 = 48.0;
/// Rows Page Up and Page Down go by.
const PAGE: usize = 8;
/// From the top of the window, where it has the room.
const TOP: f32 = 60.0;
/// Under this a window has no room for what stands at the side.
const NARROW: f32 = 560.0;
/// The height of a list with nothing in it.
const NONE: f32 = 120.0;

/// Where to go to what was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Here.
    Here,
    /// In a tab of its own.
    Aside,
}

/// What a row shows, from the left, and what it is called.
pub struct Row {
    /// For screen readers.
    pub label: String,
    /// What is in it.
    pub parts: Vec<El>,
    /// Whether what is under a heading is shown, for one that folds it.
    pub open: Option<bool>,
}

impl Row {
    /// A row with `parts`.
    pub fn new(label: impl Into<String>, parts: Vec<El>) -> Self {
        Self {
            label: label.into(),
            parts,
            open: None,
        }
    }
}

/// What a finder finds.
pub trait Finds: Sized + 'static {
    /// The key of its elements.
    const KEY: &'static str;
    /// How wide it is and how high its list can be.
    const SIZE: [f32; 2] = [620.0, 442.0];
    /// Whether the list is as high as that whatever is in it, for one that changes a lot while
    /// one types.
    const FIXED: bool = false;
    /// Whether one types to find in it. Else keys go to the kind, and `lead` stands there.
    const TYPES: bool = true;

    /// How high the one at `at` is.
    fn high(&self, at: usize) -> f32 {
        if self.is_row(at) { ROW } else { HEAD }
    }

    /// What is typed in the field.
    fn label(&self) -> String;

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

    /// The one at `at`. `marked` is the one Return chooses.
    fn row(&self, app: &App, at: usize, typed: &Typed, marked: bool) -> Row;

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

    /// What is typed is to become this.
    fn retype(&mut self) -> Option<String> {
        None
    }

    /// The row to mark after that, or once more has come in, when it is no longer the first.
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
        };
        finder.settle();
        finder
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
    pub fn mark(&mut self, at: usize) {
        self.at = at;
        self.settle();
    }

    /// Types `text` in place of what is there.
    pub fn retype(&mut self, text: &str, app: &mut App) {
        self.edit = TextEdit::new(text);
        self.look(app);
    }

    fn look(&mut self, app: &mut App) {
        let text = self.edit.text.clone();
        self.kind.typed(app, &text);
        self.mark(0);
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
            self.at = at;
        }
    }

    fn list(&self, app: &App) -> El {
        let count = self.kind.count();
        if count == 0 {
            return rune::col()
                .h_full()
                .shrink()
                .grow(1.0)
                .min_w(0.0)
                .center()
                .child(self.kind.nothing(app));
        }
        let marked = self.marked().map(|at| Self::key_of(&self.kind.id(at)));
        let rows = rune::col()
            .key(format!("{}/rows", T::KEY))
            .w_full()
            .role("listbox")
            .label(self.kind.label())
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
            .reveal_selected(true)
            .virtual_selected_row(marked.as_deref());
        let list = rune::col()
            .key(format!("{}/list", T::KEY))
            .grow(1.0)
            .min_w(0.0)
            .shrink()
            .padding(6.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(6.0)
            .child(rows);
        list.h_full()
    }

    /// The height of the list where the window has the room for it.
    fn list_high(&self) -> f32 {
        let [_, most] = T::SIZE;
        let count = self.kind.count();
        if T::FIXED {
            most
        } else if count == 0 {
            NONE
        } else {
            let high: f32 = (0..count).map(|at| self.high(at)).sum();
            (high + 12.0).min(most)
        }
    }

    fn high(&self, at: usize) -> f32 {
        self.kind.high(at)
    }

    fn key_of(id: &str) -> String {
        format!("{}/row/{id}", T::KEY)
    }

    fn row(&self, app: &App, at: usize) -> El {
        let look = &app.look;
        let c = &look.colors;
        let marked = self.marked() == Some(at);
        let typed = Typed::new(&self.edit.text);
        let Row { label, parts, open } = self.kind.row(app, at, &typed, marked);
        let id = self.kind.id(at);
        let row = rune::row()
            .key(Self::key_of(&id))
            .w_full()
            .h(self.high(at))
            .px(10.0)
            .gap(10.0)
            .items_center()
            .label(label)
            .radius(look.corner(style::CONTROL))
            .hover_group()
            .children(parts);
        let (press, aside) = (id.clone(), id);
        if !self.kind.is_row(at) {
            let Some(open) = open else {
                return row.role("presentation");
            };
            return look
                .answers(row.role("button").expanded(open), None)
                .preserve_focus_on_press(true)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    Self::press(app, &press, How::Here, tx);
                });
        }
        let row = row
            .role("option")
            .a11y_selected(marked)
            .preserve_focus_on_press(true)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let how = if tx.mods().ctrl {
                    How::Aside
                } else {
                    How::Here
                };
                Self::press(app, &press, how, tx);
            })
            .on_middle_press(move |app: &mut App, tx: &mut Tx| {
                Self::press(app, &aside, How::Aside, tx);
            });
        let row = if marked {
            row.fill(c.selected)
        } else {
            row.hover_fill(c.hover)
        };
        row.press_fill(c.press).focusable(true).no_focus_ring()
    }

    /// The row called `id` was pressed: it is looked for again, since rows move while a list is
    /// still coming in.
    pub fn press(app: &mut App, id: &str, how: How, tx: &mut Tx) {
        app.in_dialog(|finder: &mut Self, app| {
            let at = (0..finder.kind.count()).find(|at| finder.kind.id(*at) == id);
            let Some(at) = at else { return News::Some };
            if finder.kind.is_row(at) {
                finder.at = at;
            }
            let news = finder.kind.choose(app, at, how, tx);
            finder.after(app, news)
        });
    }

    /// Marks the row that the kind says is meant now.
    pub fn find_again(&mut self) {
        if let Some(at) = self.kind.settled() {
            self.mark(at);
        }
    }

    /// Takes in what the kind made of itself.
    pub fn after(&mut self, app: &mut App, news: News) -> News {
        if let Some(text) = self.kind.retype() {
            self.retype(&text, app);
            self.find_again();
            return News::Some;
        }
        if news == News::Some {
            self.settle();
        }
        news
    }
}

impl<T: Finds> Dialog for Finder<T> {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let (wide, high) = cx.window_size();
        let zoom = app.zoom();
        let (wide, high) = (wide / zoom, high / zoom);
        let [width, _] = T::SIZE;
        let field = Self::field();
        let hangs = self.kind.under().map(str::to_owned);
        let mut typing = TextField::new(look, field, &self.edit, self.kind.label())
            .icon(self.kind.icon())
            .bare()
            .first()
            .end(self.kind.end(app));
        if hangs.is_none() {
            typing = typing.large();
        }
        if let Some(at) = self.marked() {
            typing = typing.follows(Self::key_of(&self.kind.id(at)));
        }
        let typing = typing.el(
            |app: &mut App| edit_in(app, |it: &mut Self| &mut it.edit),
            |app: &mut App, _: &mut Tx| {
                app.in_dialog(|it: &mut Self, app| {
                    it.look(app);
                    News::Some
                });
            },
            |_: &mut App, _: &mut Tx| {},
        );
        let side = self.kind.side(app, wide >= NARROW);
        let middle = rune::row()
            .w_full()
            .h(self.list_high())
            .shrink()
            .min_h(0.0)
            .children(side)
            .child(self.list(app));
        let (about, wrong) = self.kind.about(app, self.marked());
        let keys = self.kind.keys();
        let hints = keys.into_iter().map(|(keys, what)| {
            let caps: Vec<String> = keys.split('+').map(str::to_owned).collect();
            rune::row()
                .gap(6.0)
                .items_center()
                .child(key_caps(look, &caps))
                .child(line(what, style::META, c.quiet))
        });
        let foot = rune::row()
            .w_full()
            .h(36.0)
            .px(16.0)
            .gap(14.0)
            .items_center()
            .child(
                line(about, style::META, if wrong { c.danger } else { c.quiet })
                    .role("status")
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .children(hints.take(if wide < NARROW { 2 } else { usize::MAX }));
        let title = self.kind.title().map(|title| {
            line(title, style::SECTION, c.ink)
                .role("heading")
                .px(16.0)
                .pt(14.0)
        });
        let lead = if T::TYPES {
            typing.w_full()
        } else {
            line(self.kind.lead(app), style::TEXT, c.quiet)
                .truncate_middle()
                .shrink()
        };
        let foot = hangs.is_none().then(|| [hairline(look), foot]);
        let field_high = if !T::TYPES || hangs.is_some() {
            38.0
        } else {
            FIELD
        };
        let panel = rune::col()
            .key(T::KEY)
            .w(width)
            .max_w_full()
            .max_h_full()
            .role("dialog")
            .label(self.kind.title().unwrap_or_else(|| self.kind.label()))
            .modal_tx(true, |app: &mut App, _: &mut Tx| app.close_dialog())
            .children(title)
            .child(
                rune::col()
                    .w_full()
                    .h(field_high)
                    .px(if hangs.is_some() { 12.0 } else { 16.0 })
                    .justify_center()
                    .child(lead),
            )
            .child(hairline(look))
            .child(middle)
            .children(foot.into_iter().flatten());
        let panel = look
            .float(panel, style::SHEET)
            .clip_soft(0.0)
            .transition(look.pops())
            .motion(look.calm());
        let layer = rune::col().key(format!("{}/layer", T::KEY)).pin(
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
        );
        if let Some(hook) = hangs {
            return layer.child(panel.anchored_fit(hook, Side::Bottom, Align::Start, 4.0));
        }
        layer
            .items_center()
            .px(16.0)
            .pt(if high < 560.0 { 12.0 } else { TOP })
            .pb(16.0)
            .child(panel)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let news = self.kind.key(app, self.marked(), event, tx);
        if news != News::None {
            return self.after(app, news);
        }
        let mods = event.mods;
        match &event.key {
            Key::Down if !mods.alt => self.step(true, 1),
            Key::Up if !mods.alt => self.step(false, 1),
            Key::PageDown if !mods.ctrl => self.step(true, PAGE),
            Key::PageUp if !mods.ctrl => self.step(false, PAGE),
            Key::Enter => {
                let how = if mods.ctrl { How::Aside } else { How::Here };
                let Some(at) = self.marked() else {
                    return News::Some;
                };
                let news = self.kind.choose(app, at, how, tx);
                return self.after(app, news);
            }
            _ => return News::None,
        }
        News::Some
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let news = self.kind.poll(app, tx);
        self.after(app, news)
    }
}

/// A heading over some rows.
pub fn heading(app: &App, name: &str, count: usize) -> Row {
    let c = &app.look.colors;
    let parts = vec![
        line(name.to_owned(), style::HEAD, c.quiet).pt(8.0),
        line(count.to_string(), style::SMALL, c.faint).pt(8.0),
    ];
    Row::new(name, parts)
}

/// A heading that folds what is under it.
pub fn folding(app: &App, name: &str, count: usize, open: bool) -> Row {
    let sign = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let c = &app.look.colors;
    let parts = vec![
        rune::icon(sign, 12.0).color(c.faint),
        line(name.to_owned(), style::HEAD, c.quiet).ml(-5.0),
        line(count.to_string(), style::SMALL, c.faint).a11y_hidden(),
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
