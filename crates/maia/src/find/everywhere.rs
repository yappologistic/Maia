//! Search Everywhere: every file and folder of the home folder by name at once, and files by
//! what they are about once the person has turned that on.

mod meaning;
mod view;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use maia_find::meaning::{Hit, Phase};
use maia_find::names::{Found, Names};

use crate::app::App;
use crate::dialog::News;
use crate::finder::{Finder, How};

pub use meaning::Kept;

/// Names shown, and how many stay when there are files that mean it as well.
const NAMES: usize = 40;
const FEW: usize = 5;
/// Files opened last that are offered before anything is typed.
const RECENT: usize = 10;
/// Files asked for by meaning.
const HITS: usize = 30;

pub(super) struct Everywhere {
    names: Names,
    /// Names looked through when `named` was made.
    seen: usize,
    /// More names may turn up.
    walking: bool,
    /// What is typed, without spaces around it.
    text: String,
    named: Vec<Found>,
    recent: Vec<PathBuf>,
    looking: Option<Receiver<Vec<PathBuf>>>,
    hits: Vec<Hit>,
    /// The question that `hits` answers.
    answered: String,
    /// What is typed is still to be asked.
    asks: bool,
    /// Files that were read when it was asked.
    read: usize,
    weak: bool,
    wrong: Option<String>,
    lines: Vec<Line>,
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Head(&'static str, usize),
    Recent(usize),
    Name(usize),
    Meant(usize),
    /// So many more that fit less.
    Weak(usize),
}

pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let home = app.engines.around.folders.home.clone();
    let names = Names::start(home, app.engines.bell.wake());
    let recent: Vec<PathBuf> = app.saved.recents.iter().take(RECENT).cloned().collect();
    // Those that were deleted since are not offered. A drive that sleeps is asked out of sight.
    let looking = app.engines.long_errand(move || {
        let still = recent
            .into_iter()
            .filter(|path| path.symlink_metadata().is_ok());
        still.collect()
    });
    let everywhere = Everywhere {
        names,
        seen: 0,
        walking: true,
        text: String::new(),
        named: Vec::new(),
        recent: Vec::new(),
        looking: Some(looking),
        hits: Vec::new(),
        answered: String::new(),
        asks: false,
        read: 0,
        weak: false,
        wrong: None,
        lines: Vec::new(),
    };
    let finder = Finder::with(everywhere, text, app);
    app.show(finder);
}

impl Everywhere {
    /// Looks for `text` from now on.
    fn ask(&mut self, app: &App, text: &str) {
        text.trim().clone_into(&mut self.text);
        self.look_for_names();
        self.wrong = None;
        self.weak = false;
        self.asks = app.meaning().is_some() && !self.text.is_empty();
        if !self.asks {
            self.hits.clear();
        }
        self.lay();
    }

    fn look_for_names(&mut self) {
        self.seen = self.names.len();
        self.named = if self.text.is_empty() {
            Vec::new()
        } else {
            self.names.find(&self.text, NAMES)
        };
    }

    /// Works out the rows.
    fn lay(&mut self) {
        self.lines.clear();
        if self.text.is_empty() {
            if !self.recent.is_empty() {
                self.lines
                    .push(Line::Head("Opened last", self.recent.len()));
                let recent = (0..self.recent.len()).map(Line::Recent);
                self.lines.extend(recent);
            }
            return;
        }
        // Hits of the question before stay until the answer is there, unless a name says it.
        let is_named = |path: &Path| self.named.iter().any(|named| named.path == path);
        let meant: Vec<usize> = (0..self.hits.len())
            .filter(|at| self.hits.get(*at).is_some_and(|hit| !is_named(&hit.path)))
            .collect();
        let strong = |at: &usize| self.hits.get(*at).is_some_and(|hit| hit.strong);
        let weak = meant.iter().filter(|at| !strong(at)).count();
        let apart = !meant.is_empty();
        let names = if apart {
            self.named.len().min(FEW)
        } else {
            self.named.len()
        };
        if apart && names > 0 {
            self.lines.push(Line::Head("Names", names));
        }
        self.lines.extend((0..names).map(Line::Name));
        if apart {
            self.lines.push(Line::Head("By meaning", meant.len()));
            let shown = meant.iter().filter(|at| self.weak || strong(at));
            self.lines.extend(shown.map(|at| Line::Meant(*at)));
            if weak > 0 && !self.weak {
                self.lines.push(Line::Weak(weak));
            }
        }
    }

    fn open(&mut self, app: &mut App, at: usize, how: How) -> News {
        let to = match self.lines.get(at) {
            Some(Line::Recent(at)) => self.recent.get(*at).cloned().map(|path| (path, false)),
            Some(Line::Name(at)) => {
                let found = self.named.get(*at);
                found.map(|found| (found.path.clone(), found.folder))
            }
            Some(Line::Meant(at)) => self.hits.get(*at).map(|hit| (hit.path.clone(), false)),
            Some(Line::Weak(_)) => {
                self.weak = true;
                self.lay();
                return News::Some;
            }
            Some(Line::Head(..)) | None => None,
        };
        let Some((path, folder)) = to else {
            return News::Some;
        };
        app.show_found(path, folder, how)
    }

    /// Asks the model as soon as it can answer, and takes in what it said.
    fn poll_meaning(&mut self, app: &mut App) -> bool {
        let Some(engine) = app.meaning_mut() else {
            return false;
        };
        let read = engine.index().files();
        // Asked while the files were still read, it was answered from the first few of them.
        let is_ready = engine.phase() == Phase::Ready;
        if !self.asks && !self.text.is_empty() && is_outdated(self.read, read, is_ready) {
            self.asks = true;
        }
        if self.asks && engine.can_answer() {
            (self.asks, self.read) = (false, read);
            engine.ask(&self.text, HITS);
        }
        let Some(answer) = engine.answer().filter(|_| !self.text.is_empty()) else {
            return false;
        };
        // While somebody types this may be the answer to fewer letters: nearer than what was there.
        self.answered = answer.question;
        match answer.hits {
            Ok(hits) => (self.hits, self.wrong) = (hits, None),
            Err(why) => {
                self.hits.clear();
                self.wrong = Some(why);
            }
        }
        true
    }

    /// Takes in what came in the background.
    fn take(&mut self, app: &mut App) -> bool {
        let mut changed = false;
        if let Some(looking) = &self.looking
            && let Ok(recent) = looking.try_recv()
        {
            (self.recent, self.looking) = (recent, None);
            changed = true;
        }
        // First whether that is all, or the last names could be missed.
        let walking = self.names.walking();
        changed |= std::mem::replace(&mut self.walking, walking) != walking;
        if self.names.len() != self.seen {
            self.look_for_names();
            changed = true;
        }
        changed |= self.poll_meaning(app);
        changed |= app.meaning_moved();
        if changed {
            self.lay();
        }
        changed
    }
}

/// Whether an answer from `then` files is worth another question now that `now` are read: once
/// all are, and on the way there whenever they have doubled, since each question holds up the
/// reading.
fn is_outdated(then: usize, now: usize, is_ready: bool) -> bool {
    now != then && (is_ready || now / 2 >= then)
}

#[cfg(test)]
mod tests;
