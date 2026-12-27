//! The filter of a list while it looks for its words inside files.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use maia_find::contents::{Search, Where};
use maia_ui::{Inks, style};
use rune::{El, Span, Tx};

use crate::app::App;
use crate::tab::{Rules, Tab, Workshop};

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
    /// None when it is to be asked anew.
    asked: Option<Asked>,
    /// The first line that matches in each file found.
    lines: HashMap<PathBuf, String>,
    /// What `lines` had when the list was worked out is still from the question before.
    old: bool,
}

impl Inside {
    /// Something was typed.
    pub fn typed(&mut self) {
        self.asked = None;
    }

    /// Whether nothing is known yet of what is typed.
    pub fn waits(&self) -> bool {
        self.asked.is_none() || self.old && self.search.is_some()
    }

    /// Whether files are still looked through, or will be.
    pub fn is_busy(&self) -> bool {
        self.search.is_some() || self.asked.is_none()
    }
}

impl Tab {
    /// Whether its filter is looked for in the text of files.
    pub fn searches_contents(&self) -> bool {
        self.inside.is_some()
    }

    /// What is typed in the filter when no name here fits it.
    pub fn not_found(&self) -> Option<&str> {
        let typed = self.filter.text.trim();
        let is_so = self.view.items.is_empty() && !self.searches_contents() && !typed.is_empty();
        is_so.then_some(typed)
    }

    /// Looks for the filter's words in files from now on, or in names again.
    pub fn search_contents(&mut self, on: bool) {
        self.inside = on.then(Inside::default);
        self.contents = None;
        self.refresh();
    }

    /// Starts, stops and takes in the search in files. True when something on screen has changed.
    pub fn poll_inside(&mut self, rules: &Rules, shop: &Workshop) -> bool {
        let Some(mut inside) = self.inside.take() else {
            return false;
        };
        let was_busy = inside.is_busy();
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
        if inside.asked.as_ref() != Some(&now) {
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
        // That the last files had nothing changes no row, but it is the end of the wait.
        let ended = was_busy && !inside.is_busy();
        self.inside = Some(inside);
        if changed {
            self.refresh();
        }
        changed || ended
    }

    /// True when the list has to be worked out again.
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
            self.underway.filtering = Some(id);
            tx.focus_when_shown(crate::chrome::filter_key(id), true);
        }
    }
}

/// The line beside a name that says where the filter's words are in the file.
pub fn found_line(tab: &Tab, id: u32, inks: Inks) -> Option<El> {
    if !tab.searches_contents() {
        return None;
    }
    let text = tab.line_in(&tab.path_of(id)?)?;
    let words = tab.wanted().words.trim();
    let found = maia_find::code::Matcher::new(words, false, false, false).ok()?;
    let mut places = Vec::new();
    found.find(text, &mut places);
    let spans = places.into_iter();
    let lit = |(from, to)| Span::new(from, to).color(inks.found).weight(650.0);
    let text = rune::rich(text.to_owned(), spans.map(lit).collect::<Vec<_>>());
    let text = text.font(style::META).color(inks.more).nowrap();
    Some(text.truncate().shrink().min_w(0.0).ml(8.0))
}
