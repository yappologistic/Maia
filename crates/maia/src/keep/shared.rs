//! The settings and what Maia remembers. Every window writes the same two files, so each takes in
//! what the others wrote.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use maia_base::files;
use maia_config::settings::RecentsStore;
use maia_config::shared::{Shared, merged};
use maia_config::{Known, Saved, Settings};

use crate::app::App;
use crate::engines::Surroundings;
use crate::manner;
use crate::welcome;

/// Seconds that changes are gathered for before they are written.
const GATHER: f64 = 1.0;
/// How long a window that closes waits for what is being written.
const LAST: Duration = Duration::from_secs(2);

/// Both files as they were last seen.
#[derive(Clone, Debug)]
pub struct Files {
    pub settings: Known<Settings>,
    pub saved: Known<Saved>,
}

impl Files {
    /// Reads them.
    pub fn load(around: &Surroundings) -> Self {
        Self {
            settings: Known::load(&around.config),
            saved: Known::load(&around.data),
        }
    }

    /// What to tell a person of those that were damaged when the window opened.
    pub fn damage(&self) -> impl Iterator<Item = String> + use<> {
        let both = [
            (
                &self.settings.aside,
                "Your settings are damaged, so these are the usual ones. Yours are kept in",
            ),
            (
                &self.saved.aside,
                "What Maia remembered is damaged, so it begins anew. The old file is kept in",
            ),
        ];
        let told = both.map(|(aside, what)| {
            let aside = maia_base::names::shown(aside.as_deref()?.as_os_str());
            Some(format!("{what} {aside}"))
        });
        told.into_iter().flatten()
    }

    /// Writes what is given over them, and looks at the others. Nothing for a file that says
    /// what it said.
    fn write(
        self,
        around: &Surroundings,
        settings: Option<&Settings>,
        saved: Option<&Saved>,
        always: bool,
    ) -> News {
        if !welcome::is_told(&self.saved.value.seen_version) {
            // The version before the big one takes settings with a new theme for damaged, and a person
            // can go back to it. Where there is no room for a copy, there is none for them either.
            let ending = format!(".before-{}", welcome::TOLD);
            let _ = files::keep_once(&around.config.join(Settings::FILE), &ending);
        }
        News {
            settings: match settings {
                Some(mine) => {
                    let written = self.settings.write(&around.config, mine, |all| all);
                    written.map(Some)
                }
                None => Ok(self.settings.newer(&around.config)),
            },
            saved: match saved {
                Some(mine) => {
                    let last = |all: Saved| if always { all } else { all.without_history() };
                    self.saved.write(&around.data, mine, last).map(Some)
                }
                None => Ok(self.saved.newer(&around.data)),
            },
        }
    }
}

/// What the files say now; `None` for one that says what it said. One may be written though the
/// other could not be.
#[derive(Debug)]
struct News {
    settings: io::Result<Option<Known<Settings>>>,
    saved: io::Result<Option<Known<Saved>>>,
}

impl News {
    /// Nobody can say.
    fn none() -> Self {
        Self {
            settings: Err(io::ErrorKind::Other.into()),
            saved: Err(io::ErrorKind::Other.into()),
        }
    }
}

/// A look at the files on the way.
#[derive(Debug)]
struct Work {
    /// What this window had when it was sent, for the files that it changed.
    settings: Option<Settings>,
    saved: Option<Saved>,
    answer: Receiver<News>,
}

/// What this window has that the files have not, and the other way round.
#[derive(Debug)]
pub(super) struct Keep {
    known: Files,
    settings: bool,
    saved: bool,
    /// Somebody wrote where the files are.
    stirred: bool,
    due: Option<f64>,
    work: Option<Work>,
    /// Writing went wrong. It is tried again with the next change, not over and over.
    failed: bool,
    /// What was said of it, which is not said again until writing went well.
    told: String,
}

impl Keep {
    pub(super) fn new(known: Files) -> Self {
        Self {
            known,
            settings: false,
            saved: false,
            stirred: false,
            due: None,
            work: None,
            failed: false,
            told: String::new(),
        }
    }

    pub(super) fn settings(&mut self) {
        (self.settings, self.failed) = (true, false);
    }

    pub(super) fn saved(&mut self) {
        (self.saved, self.failed) = (true, false);
    }
}

impl App {
    /// The folders of the two files.
    pub(crate) fn kept_in(&self) -> [PathBuf; 2] {
        let around = &self.engines.around;
        [around.config.clone(), around.data.clone()]
    }

    /// Something was written into one of them.
    pub(crate) fn kept_elsewhere(&mut self) {
        self.keep.files.stirred = true;
    }

    /// Whether what was opened may be written down.
    fn is_told(&self) -> bool {
        self.settings.recents_store == RecentsStore::Persistent
    }

    /// Sends what has changed to be written once nothing more comes with it, and says when that
    /// is. What others wrote is looked at right away.
    pub(super) fn write_files(&mut self, now: f64) -> Option<f64> {
        let told = self.is_told();
        let keep = &mut self.keep.files;
        if keep.work.is_some() {
            // Its answer wakes the window.
            return None;
        }
        if !told && !keep.failed && keep.known.saved.value.has_history() {
            keep.saved = true;
        }
        let is_new = (keep.settings || keep.saved) && !keep.failed;
        let due = is_new.then(|| *keep.due.get_or_insert(now + GATHER));
        let is_due = due.is_some_and(|due| now >= due);
        if !is_due && !std::mem::take(&mut keep.stirred) {
            return due;
        }
        let (mut settings, mut saved) = (None, None);
        if is_due {
            keep.due = None;
            settings = std::mem::take(&mut keep.settings)
                .then(|| manner::written(&self.settings, &keep.known.settings.value));
            if std::mem::take(&mut keep.saved) {
                if self.settings.recents_store == RecentsStore::Off && self.saved.has_history() {
                    self.saved = std::mem::take(&mut self.saved).without_history();
                    self.sidebar.has_gone = true;
                    self.rules_changed();
                }
                saved = Some(self.saved.clone());
            }
        }
        let (known, around) = (self.keep.files.known.clone(), self.engines.around.clone());
        let mine = (settings.clone(), saved.clone());
        let answer = self.engines.keep(move || {
            let (settings, saved) = mine;
            known.write(&around, settings.as_ref(), saved.as_ref(), told)
        });
        self.keep.files.work = Some(Work {
            settings,
            saved,
            answer,
        });
        due.filter(|_| !is_due)
    }

    /// Takes in what the files say once that is known. True when something is different here.
    pub(super) fn poll_written(&mut self) -> bool {
        let work = self.keep.files.work.take_if(|_| true);
        let Some(work) = work else { return false };
        let news = match work.answer.try_recv() {
            Err(TryRecvError::Empty) => {
                self.keep.files.work = Some(work);
                return false;
            }
            Err(TryRecvError::Disconnected) => News::none(),
            Ok(news) => news,
        };
        self.written(work, news)
    }

    fn written(&mut self, work: Work, news: News) -> bool {
        let wrote = work.settings.is_some() || work.saved.is_some();
        let keep = &mut self.keep.files;
        keep.settings |= work.settings.is_some() && news.settings.is_err();
        keep.saved |= work.saved.is_some() && news.saved.is_err();
        let mut changed = false;
        if let Some(error) = news.settings.as_ref().err().or(news.saved.as_ref().err()) {
            keep.failed = true;
            let why = maia_base::say::error(error);
            let words = format!("Your settings could not be written: {why}");
            if keep.told != words {
                keep.told.clone_from(&words);
                self.notices.complain(words);
                changed = true;
            }
        } else if wrote {
            keep.told.clear();
        }
        let keep = &mut self.keep.files;
        if let Ok(Some(now)) = news.settings {
            let was = std::mem::replace(&mut keep.known.settings, now.clone());
            let base = work.settings.unwrap_or(was.value);
            let mine = manner::written(&self.settings, &base);
            let all = manner::read(&merged(&base, &mine, &now.value));
            if all != self.settings {
                self.settings = all;
                self.settings_changed();
                changed = true;
            }
        }
        if let Ok(Some(now)) = news.saved {
            let was = std::mem::replace(&mut self.keep.files.known.saved, now.clone());
            let base = work.saved.unwrap_or(was.value).writable();
            let mut theirs = now.value;
            // By what another window may just have chosen.
            if !self.is_told() {
                // It is not written, which does not mean that it is to be forgotten here.
                theirs.recents.clone_from(&base.recents);
                theirs.visits.clone_from(&base.visits);
            }
            let all = merged(&base, &self.saved, &theirs);
            if all != self.saved {
                let was = std::mem::replace(&mut self.saved, all);
                self.sidebar.has_gone |= was.visits != self.saved.visits;
                if was.pinned != self.saved.pinned || was.recents != self.saved.recents {
                    self.rules_changed();
                }
                changed = true;
            }
        }
        if wrote {
            // The folders may be there only since now.
            self.rewatch();
        }
        changed
    }

    /// Writes all of it, since the window goes.
    pub(super) fn finish_files(&mut self) {
        if let Some(work) = self.keep.files.work.take()
            && let Ok(news) = work.answer.recv_timeout(LAST)
        {
            self.written(work, news);
        }
        let told = self.is_told();
        let keep = &self.keep.files;
        let has_untold = !told && keep.known.saved.value.has_history();
        let file = &keep.known.settings.value;
        let settings = keep.settings.then(|| manner::written(&self.settings, file));
        let saved = (keep.saved || has_untold).then_some(&self.saved);
        if settings.is_some() || saved.is_some() {
            let known = keep.known.clone();
            // Nobody is there any more to be told about what fails.
            let _ = known.write(&self.engines.around, settings.as_ref(), saved, told);
        }
    }
}
