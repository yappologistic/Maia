//! Search Everywhere: every file and folder of the home folder by name at once, and files by
//! what they are about once the person has turned that on.

mod meaning;
mod view;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use maia_find::meaning::Hit;
use maia_find::names::{Found, Names};
use rune::{Key, KeyEvent, TextEdit, Tx, WakeKey};

use super::rows::{self, step};
use crate::app::App;
use crate::dialog::{Dialog, News};

pub use meaning::Kept;

const LIST: &str = "everywhere/list";
/// Names shown, and how many stay when there are files that mean it as well.
const NAMES: usize = 40;
const FEW: usize = 5;
/// Files opened last that are offered before anything is typed.
const RECENT: usize = 10;
/// Files asked for by meaning.
const HITS: usize = 30;
/// How long the person stops typing before the model is asked: it takes a moment for each question.
const PAUSE: Duration = Duration::from_millis(200);
/// Wakes the window when the pause is over.
const ASK: WakeKey = WakeKey::new(101);

pub(super) struct Everywhere {
    names: Names,
    /// Names looked through when `named` was made.
    seen: usize,
    typed: TextEdit,
    named: Vec<Found>,
    recent: Vec<PathBuf>,
    looking: Option<Receiver<Vec<PathBuf>>>,
    hits: Vec<Hit>,
    /// The question that `hits` answers.
    answered: String,
    /// When the question typed is asked, on the window's clock.
    due: Option<f64>,
    weak: bool,
    wrong: Option<String>,
    lines: Vec<Line>,
    at: usize,
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Head(&'static str),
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
    app.show(Everywhere {
        names,
        seen: 0,
        typed: TextEdit::new(text),
        named: Vec::new(),
        recent: Vec::new(),
        looking: Some(looking),
        hits: Vec::new(),
        answered: String::new(),
        due: (!text.is_empty()).then_some(0.0),
        weak: false,
        wrong: None,
        lines: Vec::new(),
        at: 0,
    });
}

impl Everywhere {
    fn asked(&self) -> &str {
        self.typed.text.trim()
    }

    /// The text has changed: names at once, the meaning after a pause.
    fn changed(&mut self, app: &App, tx: &mut Tx) {
        self.look_for_names();
        self.wrong = None;
        self.weak = false;
        self.due = None;
        if app.meaning().is_some() && !self.asked().is_empty() {
            self.due = Some(tx.clock() + PAUSE.as_secs_f64());
            tx.wake_after_key(ASK, PAUSE);
        } else {
            self.hits.clear();
        }
        self.lay();
        self.at = self.first();
        rows::reveal(tx, LIST, 0);
    }

    fn look_for_names(&mut self) {
        self.seen = self.names.len();
        self.named = if self.asked().is_empty() {
            Vec::new()
        } else {
            self.names.find(self.asked(), NAMES)
        };
    }

    /// Works out the rows.
    fn lay(&mut self) {
        self.lines.clear();
        if self.asked().is_empty() {
            if !self.recent.is_empty() {
                self.lines.push(Line::Head("Opened last"));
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
            self.lines.push(Line::Head("Names"));
        }
        self.lines.extend((0..names).map(Line::Name));
        if apart {
            self.lines.push(Line::Head("By meaning"));
            let shown = meant.iter().filter(|at| self.weak || strong(at));
            self.lines.extend(shown.map(|at| Line::Meant(*at)));
            if weak > 0 && !self.weak {
                self.lines.push(Line::Weak(weak));
            }
        }
    }

    /// The first row that can be opened.
    fn first(&self) -> usize {
        let is_row = |line: &Line| !matches!(line, Line::Head(_));
        self.lines.iter().position(is_row).unwrap_or(0)
    }

    fn move_on(&mut self, event: &KeyEvent) -> bool {
        let count = self.lines.len();
        let bare = self.asked().is_empty();
        if !step(&mut self.at, count, event, bare) {
            return false;
        }
        // Headings are passed over, the way it goes.
        if matches!(self.lines.get(self.at), Some(Line::Head(_))) {
            let up = matches!(event.key, Key::Up | Key::PageUp);
            self.at = match self.at {
                0 if event.key == Key::Up => count.saturating_sub(1),
                0 => 1,
                at if up => at - 1,
                at => at + 1,
            };
        }
        true
    }

    fn choose(&mut self, app: &mut App, at: usize, apart: bool) -> News {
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
            Some(Line::Head(_)) | None => None,
        };
        let Some((path, folder)) = to else {
            return News::Some;
        };
        app.show_found(path, folder, apart);
        News::Close
    }

    /// Asks the model when the pause is over, and takes in what it said.
    fn poll_meaning(&mut self, app: &mut App, tx: &mut Tx) -> bool {
        let asked = self.asked().to_owned();
        let Some(engine) = app.meaning_mut() else {
            return false;
        };
        if self.due.is_some_and(|due| tx.clock() >= due) && engine.can_answer() {
            self.due = None;
            engine.ask(&asked, HITS);
        }
        let Some(answer) = engine.answer() else {
            return false;
        };
        match answer {
            Ok(hits) => (self.hits, self.answered, self.wrong) = (hits, asked, None),
            Err(why) => {
                self.hits.clear();
                self.wrong = Some(why);
            }
        }
        true
    }
}

impl Dialog for Everywhere {
    fn view(&self, app: &App, cx: &mut rune::Cx<App>) -> rune::El {
        view::view(self, app, cx)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if self.move_on(event) {
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if !rows::is_return(event, tx) {
            return News::None;
        }
        self.choose(app, self.at, event.mods.ctrl)
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let mut changed = false;
        if let Some(looking) = &self.looking
            && let Ok(recent) = looking.try_recv()
        {
            (self.recent, self.looking) = (recent, None);
            changed = true;
        }
        if self.names.len() != self.seen {
            self.look_for_names();
            changed = true;
        }
        changed |= self.poll_meaning(app, tx);
        changed |= app.meaning_moved();
        if !changed {
            return News::None;
        }
        // The same row stays under the keyboard when others come before it.
        let now = self.lines.get(self.at).copied();
        self.lay();
        let same = |line: &Line| Some(*line) == now;
        self.at = match self.lines.iter().position(same) {
            Some(at) if self.at > self.first() => at,
            _ => self.first(),
        };
        tx.instant();
        News::Some
    }
}
