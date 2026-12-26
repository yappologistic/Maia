//! Search Tabs: every open tab, and those closed lately.

use std::cmp::Reverse;

use maia_fs::fuzzy::{Scratch, Words};
use maia_ui::{line, style};
use rune::{El, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::find::rows;
use crate::finder::{self, Finds, How, Row, Shown};
use crate::panels::Id;
use crate::place;
use crate::tab::Tab;

/// Closed tabs listed, the last closed first.
const CLOSED: usize = 20;

/// A tab in the list.
struct One {
    /// Its own number.
    tab: u64,
    /// The panel it is in; `None` for one that was closed.
    panel: Option<Id>,
    title: String,
    path: String,
    within: String,
    icon: &'static rune::Icon,
}

enum Line {
    Head(&'static str, usize),
    Tab(One),
}

/// What Search Tabs lists.
#[derive(Default)]
pub struct Tabs {
    text: String,
    lines: Vec<Line>,
}

impl Tabs {
    fn one(app: &App, tab: &Tab, panel: Option<Id>) -> One {
        let above = tab.path.parent();
        let above = above.filter(|_| tab.smart.is_none() && !place::is_drawn(&tab.path));
        One {
            tab: tab.id,
            panel,
            title: app.title_of(tab),
            path: app.short(&tab.path),
            within: above.map(|above| app.short(above)).unwrap_or_default(),
            icon: app.icon_of(tab),
        }
    }

    fn look(&mut self, app: &App) {
        let open = app.panels.iter().flat_map(|panel| {
            let tabs = panel.tabs().iter();
            tabs.map(|tab| Self::one(app, tab, Some(panel.id)))
        });
        let closed = app.closed.iter().rev().take(CLOSED);
        let closed = closed.map(|tab| Self::one(app, tab, None));
        let words = Words::new(&maia_base::paths::typed(&self.text));
        let (open, closed) = (fitting(&words, open), fitting(&words, closed));
        self.lines.clear();
        for (name, tabs) in [("Open", open), ("Closed lately", closed)] {
            if !tabs.is_empty() {
                self.lines.push(Line::Head(name, tabs.len()));
                self.lines.extend(tabs.into_iter().map(Line::Tab));
            }
        }
    }
}

/// Those of `tabs` that `words` fit, the best first. Those that fit alike, as all do before
/// anything is typed, keep their order.
fn fitting(words: &Words, tabs: impl Iterator<Item = One>) -> Vec<One> {
    let mut scratch = Scratch::default();
    let fits = tabs.filter_map(|one| {
        let score = words.score(&one.title, &one.path, &mut scratch)?;
        Some((score, one))
    });
    let mut fits: Vec<_> = fits.collect();
    fits.sort_by_key(|(score, _)| Reverse(*score));
    fits.into_iter().map(|(_, one)| one).collect()
}

impl Finds for Tabs {
    const KEY: &'static str = "tabsearch";
    const WIDTH: f32 = 560.0;

    fn label(&self) -> String {
        "Search open and closed tabs".into()
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn is_row(&self, at: usize) -> bool {
        matches!(self.lines.get(at), Some(Line::Tab(_)))
    }

    fn id(&self, at: usize) -> String {
        match self.lines.get(at) {
            Some(Line::Head(name, _)) => format!("head/{name}"),
            Some(Line::Tab(one)) => one.tab.to_string(),
            None => String::new(),
        }
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown { typed, inks, .. } = shown;
        let look = &app.look;
        let c = &look.colors;
        let one = match self.lines.get(at) {
            Some(Line::Tab(one)) => one,
            Some(Line::Head(name, count)) => return finder::heading(app, name, *count),
            None => return finder::heading(app, "", 0),
        };
        let here = one.tab == app.tab().id;
        let name = rows::found(&one.title, typed, style::TEXT, inks).shrink();
        let within = line(one.within.clone(), style::META, inks.more)
            .truncate_head()
            .shrink_by(4.0);
        let sign = rune::icon(one.icon, 16.0).color(if here { c.accent_text } else { inks.more });
        let label = format!("{}, {}", one.title, one.within);
        Row::new(label, vec![sign, name, within])
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        text.clone_into(&mut self.text);
        self.look(app);
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, tx: &mut Tx) -> News {
        let Some(Line::Tab(one)) = self.lines.get(at) else {
            return News::None;
        };
        let Some(id) = one.panel else {
            if let Some(at) = app.closed.iter().position(|tab| tab.id == one.tab) {
                app.reopen(at);
            }
            return News::Close;
        };
        app.show_tab(id, one.tab, tx);
        News::Close
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(app, "No tab matches")
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![("Enter", "Go to it")]
    }
}
