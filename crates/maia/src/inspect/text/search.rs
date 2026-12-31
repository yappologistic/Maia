//! Looking for something in a text.

use std::ops::Range;

use maia_text::find::Finder;
use maia_text::large::{LargeFile, Search};
use maia_text::lines::Lines;
use maia_ui::{IconButton, TextField, hairline, icons, line, style};
use rune::{El, Tx};

use super::{Source, Text, another};
use crate::app::App;
use crate::inspect::bytes::Bytes;
use crate::inspect::show::Place;
use crate::inspect::turn::Wish;
use crate::panels::Id;

/// The height of the field and its buttons.
pub(in crate::inspect) const BAR: f32 = 42.0;

/// What is looked for in one text.
pub(in crate::inspect) enum Hunt {
    /// In lines that are in memory, with the version of them that was searched.
    Whole(Finder, u64),
    /// In a file on the disk, with how much was found when it was drawn last.
    Large(Option<Search>, (usize, bool)),
}

impl Hunt {
    pub fn finder(&self) -> Option<&Finder> {
        match self {
            Self::Whole(finder, _) => Some(finder),
            Self::Large(..) => None,
        }
    }

    pub fn query(&self) -> &str {
        match self {
            Self::Whole(finder, _) => finder.query(),
            Self::Large(search, _) => search.as_ref().map_or("", Search::query),
        }
    }

    /// The line of a large file that the current match is in.
    pub fn line(&self) -> Option<u64> {
        match self {
            Self::Whole(..) => None,
            Self::Large(search, _) => search.as_ref()?.current(),
        }
    }

    fn count(&self) -> String {
        match self {
            Self::Whole(finder, _) => finder.count(),
            Self::Large(search, _) => search.as_ref().map(Search::count).unwrap_or_default(),
        }
    }

    /// Goes to the next match or the one before.
    pub fn step(&mut self, forward: bool) {
        match self {
            Self::Whole(finder, _) => finder.step(forward),
            Self::Large(Some(search), _) => search.step(forward),
            Self::Large(None, _) => {}
        }
    }

    /// The lines are others now.
    pub fn look_again(&mut self, lines: &Lines) {
        if let Self::Whole(finder, version) = self {
            *version = another();
            finder.update(lines.text(), *version);
        }
    }

    /// Goes on in `text`, which was read anew.
    pub fn look_into(&mut self, text: &Text) {
        let query = self.query().to_owned();
        *self = Self::begin(text, &query);
    }

    fn begin(text: &Text, query: &str) -> Self {
        match &text.source {
            Source::Whole(log) => Self::in_text(log.lines().text(), query),
            Source::Large(file) => Self::in_file(file, query),
        }
    }

    /// Looks through a file on the disk.
    pub fn in_file(file: &LargeFile, query: &str) -> Self {
        Self::Large(file.search(query), (0, false))
    }

    /// Looks through a text that is in memory.
    pub fn in_text(text: &str, query: &str) -> Self {
        let mut finder = Finder::default();
        finder.set_query(query);
        let version = another();
        finder.update(text, version);
        Self::Whole(finder, version)
    }

    /// Goes to the first match that does not begin before `byte`.
    pub fn go_on_from(&mut self, byte: usize) {
        if let Self::Whole(finder, _) = self {
            for _ in 0..finder.len() {
                if finder.current().is_none_or(|hit| hit.start >= byte) {
                    return;
                }
                finder.step(true);
            }
        }
    }

    /// The matches among some bytes of a file, or that begin a little before them, and how long
    /// each is.
    pub fn places(&self, bytes: &Range<u64>) -> Option<(Vec<u64>, u64)> {
        let Self::Large(Some(search), _) = self else {
            return None;
        };
        let length = search.length() as u64;
        let start = bytes.start.saturating_sub(length);
        Some((search.within(start..bytes.end), length))
    }

    /// Whether more was found, or the search has ended.
    pub fn poll(&mut self) -> bool {
        let Self::Large(Some(search), seen) = self else {
            return false;
        };
        let now = (search.len(), search.is_done());
        let is_first = seen.0 == 0 && now.0 > 0;
        *seen = now;
        is_first
    }

    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Large(Some(search), _) if !search.is_done())
    }

    /// What it says about what was found.
    pub fn told(&self) -> (String, bool) {
        (self.count(), self.has_any())
    }

    fn has_any(&self) -> bool {
        match self {
            Self::Whole(finder, _) => !finder.is_empty(),
            Self::Large(search, _) => search.as_ref().is_some_and(|search| !search.is_empty()),
        }
    }
}

/// The key of the field one types into.
pub(in crate::inspect) fn field_key(id: Id) -> String {
    format!("inspector/{id}/find")
}

/// Has the field take the keyboard, with all that is in it selected, so that typing replaces it.
pub(in crate::inspect) fn take_keyboard(app: &mut App, id: Id) {
    app.inspect.focus = Some(id);
    let edit = &mut app.inspect.typed_mut(id).find;
    (edit.anchor, edit.focus) = (0, edit.text.len());
    app.inspect
        .then(move |tx| tx.focus_when_shown(field_key(id), false));
}

/// Whether signs and buttons beside a field would leave it no room for a word.
pub(in crate::inspect) fn is_narrow(at: Place) -> bool {
    at.size[0] < 280.0
}

/// The bar for looking for something, in a text or while it is edited.
pub(in crate::inspect) fn bar(
    app: &App,
    at: Place,
    hunt: &Hunt,
    more: bool,
    next: impl Fn(&mut App, bool, &mut Tx) + Clone + 'static,
    close: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let look = &app.look;
    let c = &look.colors;
    let id = at.panel;
    let (count, has_any) = hunt.told();
    let button = |name: &str, icon, label: &str, keys: &[&str]| {
        IconButton::new(look, at.key(name), icon, label)
            .size(26.0)
            .keys(keys.iter().map(|key| (*key).to_owned()).collect())
    };
    let on_enter = next.clone();
    let (back, on) = (next.clone(), next);
    let is_missing = !has_any && !app.inspect.typed(id).find.text.is_empty();
    // Whole words would leave nothing of the field.
    let shown = match (is_narrow(at), is_missing) {
        (true, true) => "0".to_owned(),
        (true, false) => count.replace(" of ", "/"),
        (false, _) => count.clone(),
    };
    let color = if is_missing { c.danger } else { c.quiet };
    let said = line(shown, style::META, color)
        .role("status")
        .label(count)
        .mr(4.0);
    let field = TextField::new(look, field_key(id), &app.inspect.typed(id).find, "Find");
    let field = if is_narrow(at) {
        field
    } else {
        field.icon(&icons::SEARCH)
    };
    let field = field.end([said]).el(
        move |app: &mut App| &mut app.inspect.typed_mut(id).find,
        move |app: &mut App, tx: &mut Tx| app.hunt_for(id, tx),
        move |app: &mut App, tx: &mut Tx| on_enter(app, !tx.mods().shift, tx),
    );
    let row = rune::row()
        .size(at.size[0], BAR - 1.0)
        .px(8.0)
        .gap(2.0)
        .items_center()
        .child(field.grow(1.0).shrink().mr(4.0))
        .child(
            button(
                "back",
                &icons::CHEVRON_UP,
                "Previous match",
                &["Shift", "Enter"],
            )
            .off(!has_any)
            .on_press(move |app: &mut App, tx: &mut Tx| back(app, false, tx))
            .el(),
        )
        .child(
            button("next", &icons::CHEVRON_DOWN, "Next match", &["Enter"])
                .off(!has_any)
                .on_press(move |app: &mut App, tx: &mut Tx| on(app, true, tx))
                .el(),
        )
        .child(
            button("close", &icons::X, "Close", &["Esc"])
                .on_press(move |app: &mut App, tx: &mut Tx| close(app, tx))
                .el(),
        );
    let line = (!more).then(|| hairline(look));
    rune::col().w(at.size[0]).child(row).children(line)
}

impl Text {
    /// Opens the bar, with what was looked for last.
    pub fn find(&mut self, app: &mut App, id: Id) {
        if self.hunt.is_none() {
            let query = app.inspect.typed(id).find.text.clone();
            self.hunt = Some(Hunt::begin(self, &query));
        }
        take_keyboard(app, id);
    }

    pub(super) fn stop_hunt(&mut self, tx: &mut Tx) {
        self.hunt = None;
        tx.blur();
    }

    pub(super) fn go_to_hit(&self, app: &mut App, id: Id) {
        let (line, byte) = match (&self.hunt, &self.source) {
            (Some(Hunt::Whole(finder, _)), Source::Whole(log)) => {
                let Some(found) = finder.current() else {
                    return;
                };
                let line = log.lines().line_at(found.start);
                (line, found.start - log.lines().range(line).start)
            }
            (Some(hunt), Source::Large(_)) => match hunt.line() {
                Some(line) => (line as usize, 0),
                None => return,
            },
            _ => return,
        };
        self.go_to(app, id, line, byte);
    }

    pub(super) fn next(&mut self, app: &mut App, id: Id, forward: bool, tx: &mut Tx) {
        if let Some(hunt) = &mut self.hunt {
            hunt.step(forward);
            self.go_to_hit(app, id);
            // The field keeps the keyboard: Enter goes on to the next one.
            tx.focus(field_key(id), false);
        }
    }

    pub(super) fn hunt_for(&mut self, app: &mut App, id: Id, query: &str) {
        self.hunt = Some(Hunt::begin(self, query));
        self.go_to_hit(app, id);
    }
}

impl App {
    /// Something else is looked for in the preview of the panel `id`.
    fn hunt_for(&mut self, id: Id, _: &mut Tx) {
        let query = self.inspect.typed(id).find.text.clone();
        self.with_text(id, |text, app| text.hunt_for(app, id, &query));
        if let Some(bytes) = self.inspect.show_as::<Bytes>(id) {
            bytes.hunt_for(&query);
        }
        self.hunt_while_editing(id);
    }

    /// Opens the bar in the panel `id` when what is shown there can be searched.
    pub(in crate::inspect) fn find_in(&mut self, id: Id) {
        self.with_show(id, |show, app| {
            if let Some(text) = show.as_a_mut::<Text>() {
                text.find(app, id);
            } else if let Some(bytes) = show.as_a_mut::<Bytes>() {
                bytes.find(app, id);
            }
        });
        self.find_while_editing(id);
    }

    /// Looks for something in what the keyboard is at, and opens its preview for that.
    pub(crate) fn find_in_preview(&mut self) {
        self.wish_of_preview(Wish::Find);
    }
}
