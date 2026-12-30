//! The types of what is listed, to show only some of them.

use maia_base::say;
use maia_fs::fuzzy::Needle;
use maia_fs::view::types;
use maia_ui::{Button, check_in_line, icons, line, style};
use rune::{El, Icon, KeyEvent, Tx};

use super::rows;
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, How, Row, Shown};

struct Types {
    /// Each with how many there are and an example.
    all: Vec<(String, usize, u32)>,
    /// How often the list had been worked out when they were counted.
    version: u64,
    text: String,
    fits: Vec<usize>,
}

pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let mut sheet = Types {
        all: Vec::new(),
        version: 0,
        text: String::new(),
        fits: Vec::new(),
    };
    sheet.tally(app);
    let finder = Finder::with(sheet, text, app);
    app.show(finder);
}

impl Types {
    fn tally(&mut self, app: &App) {
        let tab = app.tab();
        self.all = types(&tab.ask(&app.rules));
        self.version = tab.version;
        self.look();
    }

    fn look(&mut self) {
        let needle = Needle::new(self.text.trim());
        let all = self.all.iter().enumerate();
        self.fits = all
            .filter(|(_, (name, ..))| needle.is_empty() || needle.places(name).is_some())
            .map(|(at, _)| at)
            .collect();
    }

    fn one(&self, at: usize) -> Option<&(String, usize, u32)> {
        self.all.get(*self.fits.get(at)?)
    }

    fn toggle(&mut self, app: &mut App, at: usize) -> News {
        let Some((name, ..)) = self.one(at) else {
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
        let fits = (0..self.fits.len()).filter(|_| on);
        let names = fits
            .filter_map(|at| Some(self.one(at)?.0.clone()))
            .collect();
        let tab = app.tab_mut();
        tab.settings.only_types = names;
        tab.refresh();
        News::Some
    }
}

impl Finds for Types {
    const KEY: &'static str = "types";
    const WIDTH: f32 = 420.0;

    fn label(&self) -> String {
        "Filter types".into()
    }

    fn hint(&self, _: &App) -> String {
        format!("Filter {}…", say::count(self.all.len(), "type", "types"))
    }

    fn icon(&self) -> &'static Icon {
        &icons::FUNNEL
    }

    fn count(&self) -> usize {
        self.fits.len()
    }

    fn id(&self, at: usize) -> String {
        self.one(at)
            .map(|(name, ..)| name.clone())
            .unwrap_or_default()
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown { typed, inks, .. } = shown;
        let Some((name, count, sample)) = self.one(at) else {
            return Row::new("", Vec::new());
        };
        let (look, tab) = (&app.look, app.tab());
        let on = tab.settings.only_types.contains(name);
        let sign = tab.item(*sample);
        let sign = sign.map(|item| crate::inspect::plain_sign(look, &item, 16.0));
        let name = rows::found(name, typed, style::TEXT, inks)
            .grow(1.0)
            .shrink();
        let count = say::number(*count as u64);
        let label = format!("{}, {count}", self.id(at));
        let parts = std::iter::once(check_in_line(look, on, false))
            .chain(sign)
            .chain([name, line(count, style::META, inks.more)]);
        Row {
            checked: Some(on),
            ..Row::new(label, parts.collect())
        }
    }

    fn typed(&mut self, _: &mut App, text: &str) {
        text.clone_into(&mut self.text);
        self.look();
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, _: &mut Tx) -> News {
        self.toggle(app, at)
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, tx: &mut Tx) -> News {
        // Space is the box of a row; no type is looked for by one.
        match at {
            Some(at) if rows::is_space(event, tx) => self.toggle(app, at),
            _ => News::None,
        }
    }

    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        if app.tab().version == self.version {
            return News::None;
        }
        self.tally(app);
        News::Some
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(app, "No type by that name")
    }

    fn deeds(&self, app: &App) -> Vec<El> {
        let button = |key: &str, label: &str, on: bool| {
            Button::new(&app.look, format!("types/{key}"), label).on_press(rows::on(
                move |finder: &mut Finder<Self>, app, _| {
                    finder.work(app, |types, app| types.all(app, on))
                },
            ))
        };
        let all = app.tab().settings.only_types.is_empty();
        vec![
            button("all", "Check All", true).el(),
            button("none", "Show All", false).off(all).el(),
        ]
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }

    fn about(&self, app: &App, _: Option<usize>) -> (String, bool) {
        let words = match app.tab().settings.only_types.len() {
            0 => "Every type is shown".to_owned(),
            only => format!("Only {}", say::count(only, "type", "types")),
        };
        (words, false)
    }
}
