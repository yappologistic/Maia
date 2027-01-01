//! Updates from the project's releases. Whether there is a newer one can be asked at any time;
//! getting it and putting it in place is for the person to say.
//!
//! A check reads what the latest release is. An update downloads its build, compares it with
//! every checksum the release has for it, tries whether it runs, and puts it where the
//! installed one is; the next start runs it. On Windows its setup does that, and on macOS the
//! program of before, once Maia has closed. The program alone and an AppImage are replaced by a
//! rename. One that came in a package gets the release's package, handed to the package
//! manager, which asks for the password and goes on knowing what is installed. Nothing is sent
//! but the requests themselves.

pub(crate) mod fetch;
pub(crate) mod release;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::tool::Tools;
use maia_base::work::{self, lock};
use maia_base::{Wake, can};

use crate::program::Program;
use crate::sys::{self, update::Means};
use fetch::Fetch;
use release::{Found, is_newer};

pub use release::Release;

/// Where the releases are.
pub(crate) const REPOSITORY: &str = "yappologistic/Maia";

/// What Maia is started with to put a newer one in place while no other runs. What it needs to know
/// follows.
pub const FINISH: &str = "--finish-update";

/// Does that, and starts the Maia that is there then. Blocks.
pub fn finish(arguments: &[OsString]) -> Result<(), String> {
    sys::update::finish(arguments)
}

/// How an update stands that goes on while no Maia runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Went {
    /// This Maia is the new one, of this version.
    Well(String),
    /// Why it is not, for the person.
    Badly(String),
    /// It waits for every Maia to close, also for this one.
    Waits,
}

/// How the update went that was finished before this Maia, of `version`, was started. It is told
/// once. `cache` is Maia's own cache folder.
pub fn outcome(cache: &Path, version: &str) -> Option<Went> {
    sys::update::outcome(&cache.join(FOLDER), version)
}

/// The same once it no longer waits. Blocks, for as long as an update can take.
pub fn outcome_at_last(cache: &Path, version: &str) -> Option<Went> {
    let begun = Instant::now();
    loop {
        match outcome(cache, version) {
            Some(Went::Waits) if begun.elapsed() < LONGEST => std::thread::sleep(LOOK),
            Some(Went::Waits) => return None,
            went => return went,
        }
    }
}

/// Longer than waiting for Maia and the setup take together.
const LONGEST: Duration = Duration::from_mins(10);
/// How often is looked.
const LOOK: Duration = Duration::from_millis(500);

/// Where downloads are until they are used, in Maia's own cache folder.
const FOLDER: &str = "updates";

/// How far an update is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing was asked yet.
    Idle,
    /// Asking for the latest release.
    Checking,
    /// This is the latest.
    Latest,
    /// There is a later one.
    Available(Release),
    /// The build of this version is on its way.
    Downloading(String),
    /// Handed to the package manager, which asks for the password.
    Installing(String),
    /// In place; the next start runs it.
    Ready(String),
    /// What went wrong, for the person.
    Failed(String),
    /// This folder cannot be written to, and it was not one of Maia's packages that put the
    /// program there.
    NoWrite(PathBuf),
}

/// Checks for updates and installs them, one thing at a time, on threads of its own.
#[derive(Clone)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    /// The version of the program that runs.
    pub(crate) version: String,
    /// Gets an address.
    pub(crate) fetch: Arc<Fetch>,
    /// What puts a release in place.
    pub(crate) means: Means,
    pub(crate) wake: Wake,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Updater")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

impl Updater {
    /// One for `program`, which is of `version`. `cache` is Maia's own cache folder, `home` the
    /// person's; `wake` is called whenever the state changed.
    pub fn new(
        program: Program,
        version: &str,
        home: &Path,
        cache: &Path,
        tools: Tools,
        wake: Wake,
    ) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Idle)),
            fetch: fetch::with(&tools),
            means: Means::new(program, home, cache.join(FOLDER), tools),
            version: version.to_owned(),
            wake,
        }
    }

    /// How far it is.
    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    fn set(&self, state: State) {
        *lock(&self.state) = state;
        self.wake.wake();
    }

    /// Goes to `state` and does `work` on a thread, unless something runs already.
    fn begin(&self, state: State, work: impl FnOnce(&Self) -> State + Send + 'static) {
        {
            let mut now = lock(&self.state);
            if matches!(
                *now,
                State::Checking | State::Downloading(_) | State::Installing(_)
            ) {
                return;
            }
            *now = state;
        }
        self.wake.wake();
        let updater = self.clone();
        let started = work::start("update", move || {
            let next = work(&updater);
            updater.set(next);
        });
        if started.is_none() {
            self.set(State::Failed("The system starts no more threads".into()));
        }
    }

    /// Asks for the latest release.
    pub fn check(&self) {
        self.begin(State::Checking, |updater| {
            updater.latest().unwrap_or_else(State::Failed)
        });
    }

    /// The same for a moment that the person did not choose: when there is no answer, all is as it was
    /// before. What is returned says, no later than the state does, whether there was one. `None` while
    /// an update is on its way or ready, when nothing is asked.
    pub fn look(&self) -> Option<Receiver<bool>> {
        let before = self.state();
        if matches!(
            before,
            State::Checking | State::Downloading(_) | State::Installing(_) | State::Ready(_)
        ) {
            return None;
        }
        let (tell, told) = mpsc::channel();
        self.begin(State::Checking, move |updater| {
            let answer = updater.latest();
            // Nobody may be there any more to hear it.
            let _ = tell.send(answer.is_ok());
            // That there is no build for this system yet is an answer, but no news.
            let news = answer.ok();
            news.filter(|state| !matches!(state, State::Failed(_)))
                .unwrap_or(before)
        });
        Some(told)
    }

    /// What GitHub says. An error when it says nothing, or nothing that can be read.
    fn latest(&self) -> Result<State, String> {
        let address = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
        let answer = (self.fetch)(&address, None)?;
        Ok(match release::parse(&answer) {
            Some(Found::Release(release)) if is_newer(&self.version, &release.version) => {
                State::Available(release)
            }
            Some(Found::Incomplete(version)) if is_newer(&self.version, &version) => {
                State::Failed("The latest release has no build for this system".into())
            }
            Some(_) => State::Latest,
            None => return Err("The answer about the latest release makes no sense".into()),
        })
    }

    /// Downloads `release`, checks it, and puts it in place of the installed program. Where Maia
    /// does not replace itself, the page of the release opens, and it stays available. What is `held`
    /// is let go of when it is over.
    pub fn install(&self, release: Release, held: impl Send + 'static) {
        let state = if self.replaces_itself() {
            State::Downloading(release.version.clone())
        } else {
            State::Available(release.clone())
        };
        self.begin(state, move |updater| {
            let _held = held;
            updater.apply(release)
        });
    }

    fn apply(&self, release: Release) -> State {
        let installing = |version: &str| self.set(State::Installing(version.to_owned()));
        self.means.apply(release, &*self.fetch, &installing)
    }

    /// Whether this Maia is replaced by a newer one. Where it is not, the page to get that from opens.
    pub fn replaces_itself(&self) -> bool {
        self.means.replaces_itself()
    }

    /// Starts the new version as soon as this one has ended, which the caller sees to. Where
    /// `can::UPDATE_ON_LEAVING` says so, that is also when it is put in place.
    pub fn start_again(&self) -> Result<(), String> {
        self.means.start_again()
    }

    /// Checks and installs in one go, for the command line. Blocks.
    pub fn update_now(&self) -> Result<String, String> {
        let release = match self.latest()? {
            State::Available(release) => release,
            State::Failed(words) => return Err(words),
            _ => return Ok(format!("Maia {} is the latest", self.version)),
        };
        let number = release.number().to_owned();
        match self.apply(release) {
            State::Failed(words) => Err(words),
            State::Available(_) => Ok(format!("Maia {number} is out, on the page that opened")),
            State::NoWrite(folder) => Err(format!(
                "Can't write to {}: update Maia the way it was installed",
                maia_base::names::shown(folder)
            )),
            _ if can::UPDATE_ON_LEAVING => {
                self.start_again()?;
                Ok(format!(
                    "Close every window of Maia within a minute: Maia {number} is put in place then, and opens"
                ))
            }
            _ => Ok(format!(
                "Updated Maia {} to {number}; start it again to use it",
                self.version,
            )),
        }
    }
}
