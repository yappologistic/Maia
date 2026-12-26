//! The types of what is listed, to show only some of them.

use maia_base::say;
use maia_fs::fuzzy::Needle;
use maia_fs::view::types;
use maia_ui::{Button, Finder, TextField, check, icons, line, style};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use super::rows::{self, ONE, nothing, row, rows, status, step};
use crate::app::App;
use crate::dialog::{Dialog, News};

const LIST: &str = "types/list";
/// The rows the sheet has room for before it scrolls.
const SHOWN: usize = 12;

struct Types {
    /// Each with how many there are and an example.
    all: Vec<(String, usize, u32)>,
    /// How often the list had been worked out when they were counted.
    version: u64,
    typed: TextEdit,
    fits: Vec<usize>,
    at: usize,
}

pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let mut sheet = Types {
        all: Vec::new(),
        version: 0,
        typed: TextEdit::new(text),
        fits: Vec::new(),
        at: 0,
    };
    sheet.count(app);
    app.show(sheet);
}

impl Types {
    fn count(&mut self, app: &App) {
        let tab = app.tab();
        self.all = types(&tab.ask(&app.rules));
        self.version = tab.version;
        self.look();
    }

    fn look(&mut self) {
        let needle = Needle::new(self.typed.text.trim());
        let all = self.all.iter().enumerate();
        self.fits = all
            .filter(|(_, (name, ..))| needle.is_empty() || needle.places(name).is_some())
            .map(|(at, _)| at)
            .collect();
        self.at = self.at.min(self.fits.len().saturating_sub(1));
    }

    fn name(&self, at: usize) -> Option<&String> {
        let (name, ..) = self.all.get(*self.fits.get(at)?)?;
        Some(name)
    }

    fn toggle(&mut self, app: &mut App, at: usize) -> News {
        self.at = at;
        let Some(name) = self.name(at) else {
            return News::Some;
        };
        let tab = app.tab_mut();
        let only = &mut tab.settings.only_types;
        match only.iter().position(|known| known == name) {
            Some(at) => {
                only.remove(at);
            }
            None => only.push(name.clone()),
        }
        tab.refresh();
        News::Some
    }

    /// Checks all that fit what is typed, or none of any.
    fn all(&mut self, app: &mut App, on: bool) -> News {
        let names = (0..self.fits.len()).filter_map(|at| self.name(at).cloned());
        let names: Vec<String> = names.filter(|_| on).collect();
        let tab = app.tab_mut();
        tab.settings.only_types = names;
        tab.refresh();
        News::Some
    }
}

impl Dialog for Types {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.fits.len();
        let hint = format!("Filter {}…", say::count(self.all.len(), "type", "types"));
        let field = TextField::new(look, "types/field", &self.typed, "Filter types")
            .hint(hint)
            .icon(&icons::FUNNEL)
            .bare()
            .large()
            .follows(rows::lead(LIST, count, self.at))
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.typed),
                rows::on(|it: &mut Self, _, _| {
                    it.at = 0;
                    it.look();
                    News::Some
                }),
                |_: &mut App, _: &mut Tx| {},
            );
        let list = if count > 0 {
            rows(LIST, count, |_, _| ONE, one)
        } else {
            nothing(look, "No type by that name")
        };
        let only = app.tab().settings.only_types.len();
        let told = match only {
            0 => "Every type is shown".to_owned(),
            only => format!("Only {}", say::count(only, "type", "types")),
        };
        let button = |key: &str, label: &str, on: bool| {
            Button::new(look, format!("types/{key}"), label)
                .on_press(rows::on(move |it: &mut Self, app, _| it.all(app, on)))
        };
        Finder::new(look, "types", "Filter by Type", field)
            .width(420.0)
            .height(52.0 + 57.0 + rows::high(self.all.len().clamp(1, SHOWN), ONE))
            .body([list])
            .foot([
                status(look, told),
                button("all", "Check All", true).el(),
                button("none", "Show All", false).off(only == 0).el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if step(
            &mut self.at,
            self.fits.len(),
            event,
            self.typed.text.is_empty(),
        ) {
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        // Space is the box of a row; no type is looked for by one.
        let space = matches!(&event.key, Key::Text(text) if text == " ");
        if rows::is_return(event, tx) || space && tx.text_focused() {
            return self.toggle(app, self.at);
        }
        News::None
    }

    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        if app.tab().version == self.version {
            return News::None;
        }
        self.count(app);
        News::Some
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Types>() else {
        return rune::el();
    };
    let Some((name, count, sample)) = it.fits.get(at).and_then(|at| it.all.get(*at)) else {
        return rune::el();
    };
    let look = &app.look;
    let tab = app.tab();
    let on = tab.settings.only_types.contains(name);
    let here = at == it.at;
    let (ink, faint) = rows::inks(look, here);
    let sign = tab
        .item(*sample)
        .map(|item| crate::inspect::plain_sign(look, &item, 16.0));
    let count = say::number(*count as u64);
    row(look, ONE, here)
        .role("checkbox")
        .checked(on)
        .child(check(look, on, false))
        .children(sign)
        .child(
            rows::found(look, name, &it.typed.text, style::TEXT, ink)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(line(count, style::META, faint))
        .on_press(rows::on(move |it: &mut Types, app, _| it.toggle(app, at)))
}
