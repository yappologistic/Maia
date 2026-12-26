//! Search by meaning: a question finds files that are about the same thing, whatever their words.
//!
//! The files in the folders chosen are cut into passages, and a model gives each a fingerprint of
//! what it means. So does it the question, and those that point the same way answer it. The model
//! runs in Ollama on this computer; no other is ever asked. Nothing of this runs until a
//! [`Meaning`] is started.
//!
//! What is known is kept in a file, so only new and changed files are read again. All of it is
//! done at the lowest priority there is.

mod files;
mod http;
mod index;
mod ollama;
mod search;
mod text;
mod update;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use maia_base::tool::Tools;
use maia_base::work::{Cancel, CancelOnDrop, come_last, lock, start};
use maia_base::{Wake, say};

pub use files::is_picture;
pub use http::Local;
pub use index::Index;
pub use ollama::MODEL;
pub use search::Hit;
pub use text::terms;

use ollama::Status;

/// How long until it looks again for changed files.
const REST: Duration = Duration::from_secs(300);
/// The longest question. The model takes no more of it in.
const LONGEST: usize = 2000;

/// How it stands with the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Ollama is asked whether it is there and has the model.
    Checking,
    /// It is not running.
    NotRunning,
    /// It does not have the [`MODEL`]. [`Meaning::fetch`] gets it.
    NoModel,
    /// It downloads the model.
    Fetching {
        /// Bytes that came.
        done: u64,
        /// Bytes there are, 0 when not known.
        total: u64,
    },
    /// Files are read.
    Reading {
        /// Files done with.
        done: usize,
        /// All that there are.
        total: usize,
    },
    /// All files are read.
    Ready,
    /// It did not work, and why.
    Failed(String),
}

impl Phase {
    /// In a line, for the person.
    pub fn text(&self) -> String {
        match self {
            Self::Checking => "Looking for Ollama…".into(),
            Self::NotRunning => "Ollama isn't running, so this finds names only. Install it \
                (on Arch: pacman -S ollama) and start it, then try again."
                .into(),
            Self::NoModel => "The model (EmbeddingGemma 2, for text and pictures) isn't \
                downloaded yet."
                .into(),
            Self::Fetching { done, total } => {
                let (done, total) = (say::size(*done), say::size(*total));
                format!("Downloading the model… {done} of {total}")
            }
            Self::Reading { done, total } => {
                let (done, total) = (say::number(*done as u64), say::number(*total as u64));
                format!("Reading your files for search by meaning… {done} of {total}")
            }
            Self::Ready => "Ready".into(),
            Self::Failed(why) => why.clone(),
        }
    }
}

/// A picture made small.
#[derive(Clone, Debug)]
pub struct Shrunk {
    /// The bytes of a PNG or JPEG file.
    pub bytes: Vec<u8>,
    /// How wide the picture was before.
    pub width: u32,
    /// How high it was.
    pub height: u32,
}

/// Decodes the picture at a path and makes it small, so that neither side has more pixels than
/// said. Called on a thread, for one picture at a time.
pub type Shrink = Arc<dyn Fn(&Path, u32) -> Option<Shrunk> + Send + Sync>;

/// What [`Meaning`] works with.
#[derive(Clone)]
pub struct Settings {
    /// The folders to read.
    pub folders: Vec<PathBuf>,
    /// How to read pictures; `None` leaves them out.
    pub pictures: Option<Shrink>,
    /// Whether the computer runs on its battery. Pictures wait for power then.
    pub on_battery: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Where Ollama listens.
    pub ollama: Local,
    /// The file to keep the index in.
    pub index: PathBuf,
    /// The home folder: the names of the folders above it say nothing of a file.
    pub home: PathBuf,
    /// For `pdftotext`, without which PDFs are left out.
    pub tools: Tools,
}

/// The folders in a list like "~/Documents, ~/Notes", with `~` for `home`.
pub fn folders(list: &str, home: &Path) -> Vec<PathBuf> {
    let names = list
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let folders = names.map(|name| match name.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(name),
    });
    folders.filter(|folder| folder.is_absolute()).collect()
}

struct State {
    phase: Phase,
    index: Arc<Index>,
    /// Pictures that wait for power.
    waiting: usize,
    /// The person wants the model.
    is_wanted: bool,
    /// There is a reason to look before the rest is over.
    is_woken: bool,
}

struct Shared {
    state: Mutex<State>,
    bell: Condvar,
    /// Questions the model is asked just now.
    questions: AtomicUsize,
    wake: Wake,
}

impl Shared {
    fn index(&self) -> Arc<Index> {
        Arc::clone(&lock(&self.state).index)
    }

    fn say(&self, phase: Phase) {
        lock(&self.state).phase = phase;
        self.wake.wake();
    }

    fn show(&self, index: Arc<Index>) {
        lock(&self.state).index = index;
        self.wake.wake();
    }

    fn wait_for_power(&self, pictures: usize) {
        lock(&self.state).waiting = pictures;
    }

    fn ring(&self) {
        lock(&self.state).is_woken = true;
        self.bell.notify_all();
    }

    /// Waits until the bell is rung or it is time to look again.
    fn rest(&self) {
        let state = lock(&self.state);
        let rested = self
            .bell
            .wait_timeout_while(state, REST, |state| !state.is_woken);
        rested.unwrap_or_else(PoisonError::into_inner).0.is_woken = false;
    }

    /// Holds back while a question is asked: it must not queue behind a batch of files.
    fn let_questions_pass(&self, most: Duration, cancel: &Cancel) {
        let start = Instant::now();
        while self.questions.load(Relaxed) > 0 && start.elapsed() < most && !cancel.is_cancelled() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A question under way. Dropping it ends it.
struct Asked {
    question: String,
    answer: Receiver<Answer>,
    _stop: CancelOnDrop,
}

/// What the model said to a question.
#[derive(Debug)]
pub struct Answer {
    /// The question.
    pub question: String,
    /// The best first, or why there are none.
    pub hits: Result<Vec<Hit>, String>,
}

/// Reads the files and answers questions. Dropping it stops all of that; what was read is kept.
pub struct Meaning {
    shared: Arc<Shared>,
    ollama: Local,
    home: PathBuf,
    asked: Option<Asked>,
    /// The question after it, and the hits it may have.
    next: Option<(String, usize)>,
    stop: Cancel,
}

impl Drop for Meaning {
    fn drop(&mut self) {
        self.stop.cancel();
        self.shared.ring();
    }
}

impl Meaning {
    /// Starts to read the files, and goes on to look for changed ones every few minutes.
    pub fn start(settings: Settings, wake: Wake) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                phase: Phase::Checking,
                index: Arc::default(),
                waiting: 0,
                is_wanted: false,
                is_woken: false,
            }),
            bell: Condvar::new(),
            questions: AtomicUsize::new(0),
            wake,
        });
        let stop = Cancel::new();
        let (theirs, cancel) = (Arc::clone(&shared), stop.clone());
        let (ollama, home) = (settings.ollama, settings.home.clone());
        start("meaning", move || run(&settings, &theirs, &cancel));
        Self {
            shared,
            ollama,
            home,
            asked: None,
            next: None,
            stop,
        }
    }

    /// How it stands.
    pub fn phase(&self) -> Phase {
        lock(&self.shared.state).phase.clone()
    }

    /// What is known by now.
    pub fn index(&self) -> Arc<Index> {
        self.shared.index()
    }

    /// Whether questions can be answered: some files are read, and the model is there.
    pub fn can_answer(&self) -> bool {
        let state = lock(&self.shared.state);
        matches!(state.phase, Phase::Ready | Phase::Reading { .. }) && !state.index.files.is_empty()
    }

    /// Pictures that wait until the computer has power.
    pub fn waiting(&self) -> usize {
        lock(&self.shared.state).waiting
    }

    /// Gets the model. It is large, so only when the person said so.
    pub fn fetch(&self) {
        lock(&self.shared.state).is_wanted = true;
        self.shared.ring();
    }

    /// Looks at once: Ollama may have been started, or files changed.
    pub fn look(&self) {
        self.shared.ring();
    }

    /// Asks a question. [`answer`](Self::answer) has at most this many hits. It is answered after
    /// the one that is under way, in place of any other that waits for that: whoever types gets
    /// answers all along, and the model never has more than one question to think about.
    pub fn ask(&mut self, question: &str, most: usize) {
        let question = question.trim();
        self.next = (!question.is_empty()).then(|| (question.to_owned(), most));
        self.ask_next();
    }

    fn ask_next(&mut self) {
        if self.asked.is_some() {
            return;
        }
        let Some((question, most)) = self.next.take() else {
            return;
        };
        let (tell, answer) = channel();
        let stop = Cancel::new();
        let (shared, cancel) = (Arc::clone(&self.shared), stop.clone());
        let (home, ollama) = (self.home.clone(), self.ollama);
        let asked = question.clone();
        start("meaning question", move || {
            let hits = answer_to(&question, ollama, &home, most, &shared, &cancel);
            if tell.send(Answer { question, hits }).is_ok() {
                shared.wake.wake();
            }
        });
        self.asked = Some(Asked {
            question: asked,
            answer,
            _stop: CancelOnDrop(stop),
        });
    }

    /// The answer to a question, once, when it has come.
    pub fn answer(&mut self) -> Option<Answer> {
        let asked = self.asked.as_ref()?;
        let answer = match asked.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            // The next one is asked all the same.
            Err(TryRecvError::Disconnected) => Answer {
                question: asked.question.clone(),
                hits: Err("The question got no answer".into()),
            },
        };
        self.asked = None;
        self.ask_next();
        Some(answer)
    }
}

fn answer_to(
    question: &str,
    ollama: Local,
    home: &Path,
    most: usize,
    shared: &Shared,
    cancel: &Cancel,
) -> Result<Vec<Hit>, String> {
    let question = question.trim();
    let question = question
        .get(..question.floor_char_boundary(LONGEST))
        .unwrap_or_default();
    let input = ollama::Input::Text(format!("task: search result | query: {question}"));
    shared.questions.fetch_add(1, Relaxed);
    let prints = ollama::fingerprints(ollama, &[input], cancel);
    shared.questions.fetch_sub(1, Relaxed);
    let print = prints.map_err(http::Trouble::text)?;
    let print = print.first().map(Vec::as_slice).unwrap_or_default();
    Ok(search::search(
        &shared.index(),
        question,
        print,
        home,
        most,
        cancel,
    ))
}

/// The thread that reads: look at Ollama, get the model when it is wanted, bring the index up to
/// date, rest, and again.
fn run(settings: &Settings, shared: &Shared, cancel: &Cancel) {
    // It has all night.
    come_last();
    shared.show(Arc::new(Index::load(&settings.index)));
    let mut nothing = HashSet::new();
    while !cancel.is_cancelled() {
        shared.say(Phase::Checking);
        let status = ollama::status(settings.ollama, cancel);
        let is_wanted = std::mem::take(&mut lock(&shared.state).is_wanted);
        let phase = match status {
            Status::Absent => Phase::NotRunning,
            Status::NoModel if is_wanted => {
                let tell = |done, total| shared.say(Phase::Fetching { done, total });
                match ollama::fetch(settings.ollama, cancel, tell) {
                    Ok(()) => continue,
                    Err(trouble) => Phase::Failed(trouble.text()),
                }
            }
            Status::NoModel => Phase::NoModel,
            Status::Ready => match update::update(settings, shared, &mut nothing, cancel) {
                Ok(()) => Phase::Ready,
                Err(trouble) => Phase::Failed(trouble.text()),
            },
        };
        shared.say(phase);
        if !cancel.is_cancelled() {
            shared.rest();
        }
    }
}

#[cfg(test)]
mod tests;
