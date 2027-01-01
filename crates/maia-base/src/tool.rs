//! Programs of the system that Maia asks for help: found on `PATH`, given their arguments as a
//! list and never through a shell, bounded in time and output, and ended with their owner.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read};
use std::path::{Path, PathBuf, is_separator};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::Sockets;
use crate::pipes::{self, Ending, Listener, Teller};
use crate::sys::process::{self, Given, Group};
use crate::sys::{confine, disk, places};
use crate::work::{Cancel, lock};

/// How often a running program is looked at. Most answer sooner; waiting starts far shorter.
const LONGEST_NAP: Duration = Duration::from_millis(25);
/// The last words of a program that failed, for a message. More is never kept.
const LAST_WORDS: usize = 4 << 10;

/// The programs that are run to their end now.
static RUNS: AtomicUsize = AtomicUsize::new(0);
/// Whether they are not any more, as Maia ends.
static LEAVES: AtomicBool = AtomicBool::new(false);
/// How long Maia waits for them then: more than one that changes things is given to tidy up.
const LAST_WAIT: Duration = Duration::from_secs(6);

/// A pipe to hand to a program: what reads from it sees its end when all that write to it have
/// closed it, and no other program holds it open.
pub fn pipe() -> io::Result<(PipeReader, PipeWriter)> {
    process::pipe()
}

/// Ends the programs that still run, each in its way, and waits for that. No other runs from then
/// on: this is the last thing before Maia ends. By itself the system ends at most the programs, and
/// what they started would go on without them.
pub fn leave() {
    LEAVES.store(true, Ordering::SeqCst);
    let begun = Instant::now();
    while RUNS.load(Ordering::SeqCst) > 0 && begun.elapsed() < LAST_WAIT {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether Maia ends. A program that gave no answer then says nothing about what it was asked, so
/// that is not to be remembered.
pub fn is_leaving() -> bool {
    LEAVES.load(Ordering::SeqCst)
}

/// Counts a program for as long as it runs.
struct Run;

impl Run {
    /// Refused once Maia ends: whoever waits for the programs then does not see this one.
    fn begin() -> io::Result<Self> {
        RUNS.fetch_add(1, Ordering::SeqCst);
        let run = Self;
        if LEAVES.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(run)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        RUNS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// For [`Tool::confined`]: a program that only reads, and answers through its output.
pub const NOWHERE: [&str; 0] = [];

/// Where programs come from: the system, or a folder of stand-ins for a test. It travels with
/// the work, so a test's stand-ins are known to every thread that serves it.
#[derive(Clone, Debug, Default)]
pub struct Tools {
    source: Source,
}

#[derive(Clone, Debug, Default)]
enum Source {
    #[default]
    System,
    StandIns(Arc<Path>),
    Nowhere,
}

impl Tools {
    /// The programs of the system.
    pub fn system() -> Self {
        Self::default()
    }

    /// Only what is in `folder`. However confined they are, they may write beside it: that is how
    /// they tell a test what they were asked.
    pub fn stand_ins(folder: &Path) -> Self {
        Self {
            source: Source::StandIns(folder.into()),
        }
    }

    /// Those that may be given a stranger's file without the person asking for it, as for a small
    /// picture of it. Programs that read such files have a history, so where they cannot be shut
    /// in, as [`Tool::confined`] does, there are none.
    #[must_use]
    pub fn for_strangers(&self) -> Self {
        match self.source {
            Source::System if !crate::can::CONFINE => Self {
                source: Source::Nowhere,
            },
            _ => self.clone(),
        }
    }

    /// The full path of `name`, when it is there and can be run. An absolute path is taken as
    /// it is; a relative one is never run.
    pub fn find(&self, name: &str) -> Option<PathBuf> {
        if matches!(self.source, Source::Nowhere) {
            return None;
        }
        if name.contains(is_separator) {
            let path = PathBuf::from(name);
            return Some(path).filter(|path| path.is_absolute() && disk::is_program(path));
        }
        match &self.source {
            Source::System => find(name),
            Source::StandIns(folder) => places::program_in(folder, name),
            Source::Nowhere => None,
        }
    }

    /// The full path of a program that will run with more rights than ours, looked for only in
    /// the folders of the system. One put early on `PATH` (in `~/.local/bin`, say) would
    /// otherwise run in its place as root, or be handed the person's password.
    pub fn find_trusted(&self, name: &str) -> Option<PathBuf> {
        if name.contains(is_separator) {
            return None;
        }
        match &self.source {
            Source::System => places::trusted_programs()
                .iter()
                .find_map(|folder| places::program_in(folder, name)),
            Source::StandIns(_) | Source::Nowhere => self.find(name),
        }
    }

    /// Whether `name` is there.
    pub fn have(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// For what the system is asked to do itself, without a program: an error among stand-ins, so
    /// that no test opens a window, prints or changes the wallpaper of whoever runs it.
    pub fn reach_the_system(&self) -> io::Result<()> {
        match self.source {
            Source::System => Ok(()),
            Source::StandIns(_) | Source::Nowhere => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "there are only stand-ins here",
            )),
        }
    }

    /// `name`, ready to be given arguments. The error says that it is missing.
    pub fn tool(&self, name: &str) -> io::Result<Tool> {
        let path = self.find(name).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, format!("{name} is not installed"))
        })?;
        let mut tool = Tool::at(&path);
        if let Source::StandIns(folder) = &self.source {
            tool.notes = folder.parent().map(Path::to_owned);
        }
        Ok(tool)
    }
}

/// Looks through `PATH`, and remembers what it found for a while: menus ask on every opening.
fn find(name: &str) -> Option<PathBuf> {
    type Known = HashMap<String, (Instant, Option<PathBuf>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    const FRESH: Duration = Duration::from_secs(20);
    if let Some((at, found)) = lock(&KNOWN).get(name)
        && at.elapsed() < FRESH
    {
        return found.clone();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .filter(|folder| folder.is_absolute())
        .chain(places::more_programs())
        .find_map(|folder| places::program_in(&folder, name));
    lock(&KNOWN).insert(name.to_owned(), (Instant::now(), found.clone()));
    found
}

/// What a program answered.
#[derive(Debug)]
pub struct Answer {
    /// What it printed.
    pub out: Vec<u8>,
    /// The end of what it complained about.
    pub complaint: String,
    /// How it ended.
    pub status: ExitStatus,
}

impl Answer {
    /// Whether it says it succeeded.
    pub fn ok(&self) -> bool {
        self.status.success()
    }

    /// What it printed, as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.out).into_owned()
    }

    /// What it printed, or its complaint as an error when it failed.
    pub fn or_complaint(self) -> io::Result<Vec<u8>> {
        if self.ok() {
            return Ok(self.out);
        }
        let last = self
            .complaint
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty());
        Err(io::Error::other(
            last.unwrap_or("it stopped without saying why")
                .trim()
                .to_owned(),
        ))
    }
}

/// One run of a program, being put together.
#[derive(Debug)]
pub struct Tool {
    pub(crate) command: Command,
    input: Option<Vec<u8>>,
    input_file: Option<File>,
    timeout: Duration,
    most_output: usize,
    cancel: Cancel,
    patience: Duration,
    confined: Option<(Vec<PathBuf>, Sockets)>,
    /// Where a stand-in may write what it saw.
    notes: Option<PathBuf>,
    /// The files it was given.
    given: Vec<Given>,
}

impl Tool {
    /// The program at `path`, ready to be given arguments. A relative path is refused: what it
    /// names depends on the folder Maia happens to run in.
    pub fn program(path: &Path) -> io::Result<Self> {
        if path.is_absolute() && disk::is_program(path) {
            return Ok(Self::at(path));
        }
        let words = format!("{} is no program", path.display());
        Err(io::Error::new(io::ErrorKind::NotFound, words))
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "this is the place the rule sends everyone to"
    )]
    fn at(path: &Path) -> Self {
        Self {
            command: Command::new(path),
            input: None,
            input_file: None,
            timeout: Duration::from_secs(30),
            most_output: 64 << 20,
            cancel: Cancel::new(),
            patience: Duration::ZERO,
            confined: None,
            notes: None,
            given: Vec::new(),
        }
    }

    /// Adds an argument. Paths go after `--` or as absolute ones, so none reads as an option.
    #[must_use]
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.command.arg(arg);
        self
    }

    /// Adds several arguments.
    #[must_use]
    pub fn args<A: AsRef<OsStr>>(mut self, args: impl IntoIterator<Item = A>) -> Self {
        self.command.args(args);
        self
    }

    /// Sets a variable of its environment.
    #[must_use]
    pub fn env(mut self, name: &str, value: impl AsRef<OsStr>) -> Self {
        self.command.env(name, value);
        self
    }

    /// Takes a variable out of its environment.
    #[must_use]
    pub fn without_env(mut self, name: &str) -> Self {
        self.command.env_remove(name);
        self
    }

    /// The folder it runs in.
    #[must_use]
    pub fn within(mut self, folder: &Path) -> Self {
        self.command.current_dir(folder);
        self
    }

    /// What it reads from its input. Without this it finds the input empty.
    #[must_use]
    pub fn input(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.input = Some(bytes.into());
        self
    }

    /// An open file that it reads from its input: large ones need not go through our memory, and
    /// the program never sees a name it could take for something else.
    #[must_use]
    pub fn input_file(mut self, file: File) -> Self {
        self.input_file = Some(file);
        self
    }

    /// The longest it may take; 30 seconds when not said.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The most it may print, in bytes; 64 MB when not said. More ends it with an error.
    #[must_use]
    pub fn most_output(mut self, bytes: usize) -> Self {
        self.most_output = bytes;
        self
    }

    /// Ends it when `cancel` is given.
    #[must_use]
    pub fn cancel(mut self, cancel: &Cancel) -> Self {
        self.cancel = cancel.clone();
        self
    }

    /// For a program that changes things: when it has to be stopped it is asked to, and only
    /// killed once `patience` is over, so that it can take its lock files and half-written files
    /// away. Without this it is killed at once.
    #[must_use]
    pub fn gently(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// Gives it a file that holds `bytes`, as its next argument with `before` in front of it: for
    /// more names than a command takes. Nobody else sees it, and it is gone when the program is. It is there to be read once.
    pub fn file(mut self, before: &str, bytes: &[u8]) -> io::Result<Self> {
        self.given
            .push(Given::to(&mut self.command, before, bytes)?);
        Ok(self)
    }

    /// For a program that opens files which strangers made. It cannot reach the network, gain
    /// rights, or change anything outside of the folders `writable`, which have to exist; it can
    /// still read. What the system cannot take away is left out, see [`crate::can::CONFINE`].
    #[must_use]
    pub fn confined<P: AsRef<Path>>(
        mut self,
        writable: impl IntoIterator<Item = P>,
        sockets: Sockets,
    ) -> Self {
        let writable = writable.into_iter().map(|at| at.as_ref().to_owned());
        self.confined = Some((writable.collect(), sockets));
        self
    }

    /// Runs it to its end and gives back what it said. Blocks: for a worker, never the frame.
    pub fn run(mut self) -> io::Result<Answer> {
        self.prepare()?;
        self.command
            .stdin(match (self.input_file.take(), &self.input) {
                (Some(file), _) => file.into(),
                (None, Some(_)) => Stdio::piped(),
                (None, None) => Stdio::null(),
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let told = self.input.take().unwrap_or_default();
        let (cancel, timeout) = (self.cancel.clone(), self.timeout);
        let (patience, most_output) = (self.patience, self.most_output);
        let _run = Run::begin()?;
        let mut running = self.spawn()?;
        let mut talk = Talk::with(&mut running.child, told)?;
        let begun = Instant::now();
        let ended = loop {
            talk.wait()?;
            if let Some(status) = running.child.try_wait()? {
                break Ok(status);
            }
            if cancel.is_cancelled() || LEAVES.load(Ordering::SeqCst) {
                break Err(io::ErrorKind::Interrupted.into());
            }
            if begun.elapsed() > timeout {
                break Err(io::Error::new(io::ErrorKind::TimedOut, "it took too long"));
            }
            if talk.out.len() > most_output {
                break Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    "it said too much",
                ));
            }
        };
        let status = match ended {
            Ok(status) => status,
            Err(error) => {
                running.ask_to_end(&mut talk, patience);
                return Err(error);
            }
        };
        // What it said last is still in the pipes. A child it left behind may hold them open for
        // as long as it lives, so only what is there now is waited for.
        talk.rest()?;
        if talk.out.len() > most_output {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "it said too much",
            ));
        }
        trim(&mut talk.complaint, LAST_WORDS);
        let complaint = String::from_utf8_lossy(&talk.complaint).into_owned();
        Ok(Answer {
            out: std::mem::take(&mut talk.out),
            complaint,
            status,
        })
    }

    /// It ends when we do, with all it started. The terminal Maia was started from is not its own:
    /// one that wants a password reads it from its input, where the terminal would leave it
    /// waiting for keys that never come.
    fn prepare(&mut self) -> io::Result<()> {
        if let Some((writable, sockets)) = self.confined.take() {
            let writable = writable.iter().chain(&self.notes);
            let writable: Vec<&Path> = writable.map(PathBuf::as_path).collect();
            confine::confine(&mut self.command, &writable, sockets)?;
        }
        // Not before: a system may confine it by putting another command in the place of this one.
        process::ends_with_us(&mut self.command, !self.patience.is_zero());
        Ok(())
    }

    /// Starts what was prepared.
    pub(crate) fn spawn(mut self) -> io::Result<Running> {
        for given in &self.given {
            given.keep_open(&mut self.command);
        }
        let child = process::spawn(&mut self.command)?;
        Ok(Running {
            group: Group::of(&child),
            child,
            _given: self.given,
        })
    }

    /// Starts it and leaves it to the caller, who reads and writes its pipes. It is killed when
    /// the [`Running`] is dropped, and when the thread that started it ends.
    pub fn start(mut self, stdin: Stdio, stdout: Stdio, stderr: Stdio) -> io::Result<Running> {
        self.prepare()?;
        self.command.stdin(stdin).stdout(stdout).stderr(stderr);
        self.spawn()
    }

    /// Starts a program that outlives us, such as the one a file opens in. Someone still has to
    /// wait for it, so a thread does. Of what it could read only [`Self::input_file`] is given to it.
    pub fn launch(mut self) -> io::Result<()> {
        let input = self.input_file.take();
        self.command
            .stdin(input.map_or_else(Stdio::null, Stdio::from))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        process::on_its_own(&mut self.command);
        let mut child = process::spawn(&mut self.command)?;
        crate::work::start("launched", move || drop(child.wait()));
        Ok(())
    }
}

/// The pipes of a running program, all served by the thread that waits for it.
struct Talk {
    teller: Option<Teller>,
    from_out: Option<Listener>,
    from_err: Option<Listener>,
    ending: Ending,
    out: Vec<u8>,
    complaint: Vec<u8>,
}

impl Talk {
    fn with(child: &mut Child, told: Vec<u8>) -> io::Result<Self> {
        let teller = child.stdin.take().map(|input| Teller::new(input, told));
        Ok(Self {
            teller: teller.transpose()?,
            from_out: child.stdout.take().map(Listener::new).transpose()?,
            from_err: child.stderr.take().map(Listener::new).transpose()?,
            ending: Ending::of(child),
            out: Vec::new(),
            complaint: Vec::new(),
        })
    }

    /// Sleeps until a pipe is ready, the program ends or it is time to look for a cancel, then
    /// serves the pipes.
    fn wait(&mut self) -> io::Result<()> {
        let listeners = self.from_out.iter().chain(&self.from_err);
        pipes::wait(
            self.teller.as_ref(),
            listeners,
            &mut self.ending,
            LONGEST_NAP,
        )?;
        self.serve()
    }

    /// Moves what can be moved now, a little of each pipe at a time.
    fn serve(&mut self) -> io::Result<()> {
        if let Some(teller) = &mut self.teller {
            teller.go_on();
        }
        if take(&mut self.from_out, &mut self.out)? {
            self.from_out = None;
        }
        if take(&mut self.from_err, &mut self.complaint)? {
            self.from_err = None;
        }
        if self.complaint.len() > 16 * LAST_WORDS {
            trim(&mut self.complaint, LAST_WORDS);
        }
        Ok(())
    }

    /// Reads what nobody wants to know any more.
    fn pass_over(&mut self) {
        let _ = self.serve();
        self.out.clear();
        self.complaint.clear();
    }

    /// Reads what is left, once the program has ended.
    fn rest(&mut self) -> io::Result<()> {
        self.teller = None;
        loop {
            let before = (self.out.len(), self.complaint.len());
            self.serve()?;
            if before == (self.out.len(), self.complaint.len()) {
                return Ok(());
            }
        }
    }
}

/// Reads once from `pipe`; true when it is at its end.
fn take(pipe: &mut Option<impl Read>, into: &mut Vec<u8>) -> io::Result<bool> {
    const CHUNK: usize = 64 << 10;
    let Some(pipe) = pipe else { return Ok(false) };
    let before = into.len();
    into.resize(before + CHUNK, 0);
    let read = pipe.read(into.get_mut(before..).unwrap_or_default());
    into.truncate(before + read.as_ref().map_or(0, |&n| n));
    match read {
        Ok(n) => Ok(n == 0),
        Err(error) if again(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

fn again(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Keeps the last `most` bytes.
fn trim(bytes: &mut Vec<u8>, most: usize) {
    bytes.drain(..bytes.len().saturating_sub(most));
}

/// A program that runs. Dropping this ends it.
#[derive(Debug)]
pub struct Running {
    /// The program itself, for its pipes and its number.
    pub child: Child,
    group: Group,
    _given: Vec<Given>,
}

impl Running {
    /// Has it stand still, for a job that is paused.
    pub fn pause(&self) {
        self.group.pause();
    }

    /// Lets it go on.
    pub fn resume(&self) {
        self.group.resume();
    }

    /// Bytes it has read so far, where the system counts them.
    pub fn bytes_read(&self) -> Option<u64> {
        process::bytes_read(&self.child, &self.group)
    }

    /// Asks it to end, with all it started, waits for that no longer than `patience`, and kills
    /// what is left then. What it still says goes nowhere, but there is somebody it can say it to:
    /// one that finds its pipe closed ends there and then, with its lock files in place.
    fn ask_to_end(&mut self, talk: &mut Talk, patience: Duration) {
        // Not once it was waited for, as in `end`.
        if patience.is_zero() || !matches!(self.child.try_wait(), Ok(None)) {
            return;
        }
        self.group.ask_to_end();
        let begun = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) || !self.group.is_over() {
            if begun.elapsed() > patience {
                return self.group.kill();
            }
            talk.pass_over();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Kills it with all it started and waits for it, so nothing is left behind.
    pub fn end(&mut self) {
        // Not once it was waited for: its number may belong to someone else by then.
        if let Ok(None) = self.child.try_wait() {
            self.group.kill();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests;
