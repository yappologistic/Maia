//! The filter of a list while it looks for its words inside files.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_find::contents::{Search, Where};
use maia_ui::style;
use rune::{Color, El, Span, Tx};

use crate::app::App;
use crate::tab::{Rules, Tab, Workshop};

/// How long the person stops typing before files are read.
const PAUSE: Duration = Duration::from_millis(150);
/// Files kept with their line. A search that finds more is too wide to go through, and each line
/// takes some two hundred bytes.
const MOST: usize = 50_000;

/// What was asked, to see when the answer is no longer the right one.
#[derive(Clone, PartialEq)]
struct Asked {
    words: String,
    flat: bool,
    hidden: bool,
    open: Arc<HashSet<PathBuf>>,
    /// How often the folder had been read.
    reads: u64,
}

/// A list's search in the text of its files.
#[derive(Default)]
pub struct Inside {
    search: Option<Search>,
    asked: Option<Asked>,
    /// The first line that matches in each file found.
    lines: HashMap<PathBuf, String>,
    /// What `lines` had when the list was worked out is still from the question before.
    old: bool,
    /// Something was typed, and this is when it is looked for.
    due: Option<Instant>,
}

impl Inside {
    /// Something was typed.
    pub fn typed(&mut self) {
        self.due = Some(Instant::now() + PAUSE);
    }

    /// Whether files are still looked through, or will be in a moment.
    pub fn is_busy(&self) -> bool {
        self.search.is_some() || self.due.is_some()
    }

    /// How long until what was typed is looked for.
    pub fn due_in(&self) -> Option<Duration> {
        self.due
            .map(|due| due.saturating_duration_since(Instant::now()))
    }
}

impl Tab {
    /// Whether its filter is looked for in the text of files.
    pub fn searches_contents(&self) -> bool {
        self.inside.is_some()
    }

    /// Looks for the filter's words in files from now on, or in names again.
    pub fn search_contents(&mut self, on: bool) {
        self.inside = on.then(Inside::default);
        self.contents = None;
        self.refresh();
    }

    /// Starts, stops and takes in the search in files. True when the list has to be worked out
    /// again.
    pub fn poll_inside(&mut self, rules: &Rules, shop: &Workshop) -> bool {
        let Some(mut inside) = self.inside.take() else {
            return false;
        };
        if inside.due.is_some_and(|due| due <= Instant::now()) {
            inside.due = None;
        }
        let now = Asked {
            words: self.wanted().words.clone(),
            flat: self.flat,
            hidden: rules.show_hidden,
            open: if self.is_tree() {
                Arc::clone(&self.open)
            } else {
                Arc::default()
            },
            reads: self.reads(),
        };
        let mut changed = false;
        if inside.due.is_none() && inside.asked.as_ref() != Some(&now) {
            let folders = || std::iter::once(&self.path).chain(now.open.iter());
            let place = if now.flat {
                Where::Below(self.path.clone())
            } else {
                Where::In(folders().cloned().collect())
            };
            inside.search = Search::start(&now.words, place, now.hidden, shop.wake.clone());
            inside.asked = Some(now);
            inside.old = true;
            if inside.search.is_none() {
                // Nothing to look for: everything is listed, or what the conditions leave.
                inside.lines.clear();
                self.contents = None;
                changed = true;
            }
        }
        changed |= self.take_inside(&mut inside);
        self.inside = Some(inside);
        if changed {
            self.refresh();
        }
        changed
    }

    fn take_inside(&mut self, inside: &mut Inside) -> bool {
        let Some(search) = &inside.search else {
            return false;
        };
        let done = search.done();
        let found = search.take();
        if found.is_empty() && !done {
            return false;
        }
        let first = std::mem::take(&mut inside.old);
        if first {
            // The files of the question before stay until there is something to take their place.
            inside.lines.clear();
            self.contents = Some(Arc::default());
        }
        let changed = first || !found.is_empty();
        if let Some(files) = &mut self.contents {
            let files = Arc::make_mut(files);
            for (file, line) in found {
                files.insert(file.clone());
                inside.lines.insert(file, line);
            }
        }
        if done || inside.lines.len() >= MOST {
            inside.search = None;
        }
        changed
    }

    /// The first line with what is looked for in the file at `path`.
    pub fn line_in(&self, path: &std::path::Path) -> Option<&str> {
        self.inside.as_ref()?.lines.get(path).map(String::as_str)
    }
}

impl App {
    /// Turns the search in files on or off for the list in front.
    pub(super) fn toggle_contents(&mut self, tx: &mut Tx) {
        let id = self.panels.active();
        let on = !self.tab().searches_contents();
        self.tab_mut().search_contents(on);
        if on {
            self.filtering = Some(id);
            tx.focus_when_shown(crate::chrome::filter_key(id), true);
        }
    }
}

/// The line beside a name that says where the filter's words are in the file.
pub fn found_line(app: &App, tab: &Tab, id: u32, ink: Color) -> Option<El> {
    if !tab.searches_contents() {
        return None;
    }
    let text = tab.line_in(&tab.path_of(id)?)?;
    let words = tab.wanted().words.trim();
    let c = &app.look.colors;
    let found = maia_find::code::Matcher::new(words, false, false, false).ok()?;
    let mut places = Vec::new();
    found.find(text, &mut places);
    let spans = places.into_iter();
    let lit = |(from, to)| Span::new(from, to).color(c.accent_text).weight(650.0);
    let text = rune::rich(text.to_owned(), spans.map(lit).collect::<Vec<_>>());
    let text = text.font(style::META).color(ink).nowrap();
    Some(text.truncate().shrink().min_w(0.0).ml(8.0))
}
