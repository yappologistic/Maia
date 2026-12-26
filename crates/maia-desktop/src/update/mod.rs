//! Updates from the project's releases, only when the person asks.
//!
//! A check reads what the latest release is. An update downloads its build, compares it with
//! every checksum the release has for it, tries whether it runs, and puts it where the
//! installed one is; the next start runs it. The program alone and an AppImage are replaced by
//! a rename. One that came in a package gets the release's package, handed to the package
//! manager, which asks for the password and goes on knowing what is installed. Nothing is sent
//! but the requests themselves.

mod apply;
mod fetch;
mod release;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::{self, lock};

use crate::program::Program;
use apply::{Installed, Outside};
use release::{Found, is_newer};

pub use release::Release;

/// Where the releases are.
pub const REPOSITORY: &str = "yappologistic/Maia";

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
#[derive(Clone, Debug)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    program: Program,
    home: PathBuf,
    tools: Tools,
    /// Where a package waits for its manager.
    waiting: PathBuf,
    /// The version of the program that runs.
    version: String,
    outside: Outside,
    wake: Wake,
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
            outside: Outside::real(&tools),
            home: home.to_owned(),
            waiting: cache.join("updates"),
            version: version.to_owned(),
            program,
            tools,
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

    fn latest(&self) -> Result<State, String> {
        let address = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
        let answer = self.outside.read(&address)?;
        Ok(match release::parse(&answer) {
            Some(Found::Release(release)) if is_newer(&self.version, &release.version) => {
                State::Available(release)
            }
            Some(Found::Incomplete(version)) if is_newer(&self.version, &version) => {
                State::Failed("The latest release has no build for this system".into())
            }
            Some(_) => State::Latest,
            None => State::Failed("The answer about the latest release makes no sense".into()),
        })
    }

    /// Downloads `release`, checks it, and puts it in place of the installed program.
    pub fn install(&self, release: Release) {
        let state = State::Downloading(release.version.clone());
        self.begin(state, move |updater| updater.apply(&release));
    }

    fn apply(&self, release: &Release) -> State {
        let how = Installed::find(&self.program, &self.home, &self.tools);
        if let Installed::Elsewhere(folder) = how {
            return State::NoWrite(folder);
        }
        let installing = || self.set(State::Installing(release.version.clone()));
        match self.put_in_place(release, &how, &installing) {
            Ok(()) => State::Ready(release.version.clone()),
            Err(words) => State::Failed(words),
        }
    }

    /// Checks and installs in one go, for the command line. Blocks.
    pub fn update_now(&self) -> Result<String, String> {
        let release = match self.latest()? {
            State::Available(release) => release,
            State::Failed(words) => return Err(words),
            _ => return Ok(format!("Maia {} is the latest", self.version)),
        };
        match self.apply(&release) {
            State::Failed(words) => Err(words),
            State::NoWrite(folder) => Err(format!(
                "Can't write to {}: update Maia the way it was installed",
                folder.display()
            )),
            _ => Ok(format!(
                "Updated Maia {} to {}; start it again to use it",
                self.version,
                release.number()
            )),
        }
    }

    /// Starts the new version as soon as this one has ended, which the caller sees to.
    pub fn start_again(&self) -> Result<(), String> {
        // One that started sooner would find this one and hand over to it.
        let script = "n=0; while kill -0 \"$1\" 2>/dev/null && [ $n -lt 200 ]; do \
                      sleep 0.1; n=$((n+1)); done; exec \"$2\"";
        let started = self.tools.tool("sh").and_then(|tool| {
            let tool = tool.args(["-c", script, "sh", &std::process::id().to_string()]);
            tool.arg(self.program.starts()).within(&self.home).launch()
        });
        started.map_err(|error| maia_base::say::error(&error))
    }
}
