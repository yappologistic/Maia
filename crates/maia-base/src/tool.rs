//! Programs of the system that Maia asks for help: found on `PATH`, given their arguments as a
//! list and never through a shell, bounded in time and output, and ended with their owner.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, kill_process_group, pidfd_open};

use crate::sys::confine::Sockets;
use crate::work::{Cancel, lock};

/// How often a running program is looked at. Most answer sooner; waiting starts far shorter.
const LONGEST_NAP: Duration = Duration::from_millis(25);
/// The last words of a program that failed, for a message. More is never kept.
const LAST_WORDS: usize = 4 << 10;

/// For [`Tool::confined`]: a program that only reads, and answers through its output.
pub const NOWHERE: [&str; 0] = [];

/// Where programs come from: the system, or a folder of stand-ins for a test. It travels with
/// the work, so a test's stand-ins are known to every thread that serves it.
#[derive(Clone, Debug, Default)]
pub struct Tools {
    stand_ins: Option<Arc<Path>>,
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
            stand_ins: Some(folder.into()),
        }
    }

    /// The full path of `name`, when it is there and can be run. An absolute path is taken as
    /// it is; a relative one is never run.
    pub fn find(&self, name: &str) -> Option<PathBuf> {
        if name.contains('/') {
            return Some(PathBuf::from(name)).filter(|path| path.is_absolute() && runs(path));
        }
        match &self.stand_ins {
            Some(folder) => Some(folder.join(name)).filter(|path| runs(path)),
            None => find(name),
        }
    }

    /// The full path of a program that will run with more rights than ours, looked for only in
    /// the folders of the system. One put early on `PATH` (in `~/.local/bin`, say) would
    /// otherwise run in its place as root, or be handed the person's password.
    pub fn find_trusted(&self, name: &str) -> Option<PathBuf> {
        // NixOS and Guix keep the setuid copies and the system's programs below /run.
        const FOLDERS: [&str; 8] = [
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
            "/run/wrappers/bin",
            "/run/setuid-programs",
            "/run/current-system/sw/bin",
            "/run/current-system/profile/bin",
        ];
        if name.contains('/') {
            return None;
        }
        match &self.stand_ins {
            Some(_) => self.find(name),
            None => FOLDERS
                .iter()
                .map(|folder| Path::new(folder).join(name))
                .find(|path| runs(path)),
        }
    }

    /// Whether `name` is there.
    pub fn have(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// `name`, ready to be given arguments. The error says that it is missing.
    pub fn tool(&self, name: &str) -> io::Result<Tool> {
        let path = self.find(name).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, format!("{name} is not installed"))
        })?;
        let mut tool = Tool::at(&path);
        let beside = self.stand_ins.as_ref().and_then(|folder| folder.parent());
        tool.notes = beside.map(Path::to_owned);
        Ok(tool)
    }
}

fn runs(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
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
        .map(|folder| folder.join(name))
        .find(|path| runs(path));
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
    command: Command,
    input: Option<Vec<u8>>,
    input_file: Option<File>,
    timeout: Duration,
    most_output: usize,
    cancel: Cancel,
    patience: Duration,
    confined: Option<(Vec<PathBuf>, Sockets)>,
    /// Where a stand-in may write what it saw.
    notes: Option<PathBuf>,
}

impl Tool {
    /// The program at `path`, ready to be given arguments. A relative path is refused: what it
    /// names depends on the folder Maia happens to run in.
    pub fn program(path: &Path) -> io::Result<Self> {
        if path.is_absolute() && runs(path) {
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

    /// Lets it open `file` as `/proc/self/fd/N`, with the number that the file has here.
    #[must_use]
    pub fn hand(mut self, file: impl Into<OwnedFd>) -> Self {
        crate::sys::process::keep_open(&mut self.command, file.into());
        self
    }

    /// For a program that opens files which strangers made. It cannot reach the network, gain
    /// rights, or change anything outside of the folders `writable`, which have to exist; it can
    /// still read. What the kernel is too old for is left out. A program that a snap or firejail
    /// stands for is left alone: it is shut in already, and needs rights to do that to itself.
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
        let mut running = Running(self.command.spawn()?);
        let mut talk = Talk::with(&mut running.0, self.input.take().unwrap_or_default())?;
        let begun = Instant::now();
        let mut nap = Duration::from_micros(200);
        let ended = loop {
            talk.wait(nap)?;
            if let Some(status) = running.0.try_wait()? {
                break Ok(status);
            }
            if self.cancel.is_cancelled() {
                break Err(io::ErrorKind::Interrupted.into());
            }
            if begun.elapsed() > self.timeout {
                break Err(io::Error::new(io::ErrorKind::TimedOut, "it took too long"));
            }
            if talk.out.len() > self.most_output {
                break Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    "it said too much",
                ));
            }
            nap = (nap * 2).min(LONGEST_NAP);
        };
        let status = match ended {
            Ok(status) => status,
            Err(error) => {
                running.ask_to_end(self.patience);
                return Err(error);
            }
        };
        // What it said last is still in the pipes. A child it left behind may hold them open for
        // as long as it lives, so only what is there now is waited for.
        talk.rest()?;
        if talk.out.len() > self.most_output {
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

    /// It ends when we do, and leads a group, so that ending it ends what it started too. The
    /// terminal Maia was started from is not its own: one that wants a password reads it from its
    /// input, where the terminal would leave it waiting for keys that never come.
    fn prepare(&mut self) -> io::Result<()> {
        let signal = if self.patience.is_zero() {
            Signal::KILL
        } else {
            Signal::TERM
        };
        crate::sys::process::end_with_us(&mut self.command, signal);
        crate::sys::process::own_session(&mut self.command);
        if let Some((writable, sockets)) = self.confined.take()
            && !shuts_itself_in(Path::new(self.command.get_program()))
        {
            let writable = writable.iter().chain(&self.notes);
            let writable: Vec<&Path> = writable.map(PathBuf::as_path).collect();
            crate::sys::confine::confine(&mut self.command, &writable, sockets)?;
        }
        Ok(())
    }

    /// Starts it and leaves it to the caller, who reads and writes its pipes. It is killed when
    /// the [`Running`] is dropped, and when the thread that started it ends.
    pub fn start(mut self, stdin: Stdio, stdout: Stdio, stderr: Stdio) -> io::Result<Running> {
        self.prepare()?;
        self.command.stdin(stdin).stdout(stdout).stderr(stderr);
        self.command.spawn().map(Running)
    }

    /// Starts it on the far end of a terminal, as the leader of a session of its own.
    pub fn start_in_terminal(mut self, terminal: OwnedFd) -> io::Result<Running> {
        let copy = || terminal.try_clone().map(Stdio::from);
        self.command.stdin(copy()?).stdout(copy()?).stderr(copy()?);
        crate::sys::process::own_terminal(&mut self.command, terminal);
        self.command.spawn().map(Running)
    }

    /// Starts a program that outlives us, such as the one a file opens in. Someone still has to
    /// wait for it, so a thread does.
    pub fn launch(mut self) -> io::Result<()> {
        self.command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // A group of its own: Ctrl+C in the terminal Maia came from is not for it.
            .process_group(0);
        let mut child = self.command.spawn()?;
        crate::work::start("launched", move || drop(child.wait()));
        Ok(())
    }
}

/// Whether the program at `path` starts through one that confines it: `/snap/bin/ffmpeg` leads to
/// `snap`, and firejail puts links to itself where programs are looked for first.
fn shuts_itself_in(path: &Path) -> bool {
    let real = std::fs::canonicalize(path).unwrap_or_default();
    path.starts_with("/snap/bin")
        || real.starts_with("/snap")
        || matches!(real.file_name(), Some(name) if name == "snap" || name == "firejail")
}

/// The pipes of a running program, all served by the thread that waits for it: whichever is
/// ready is read or written, so neither side ever waits for the other.
struct Talk {
    input: Option<ChildStdin>,
    told: Vec<u8>,
    told_so_far: usize,
    from_out: Option<ChildStdout>,
    from_err: Option<ChildStderr>,
    /// Becomes readable when the program ends. Kernels before 5.3 have none.
    ended: Option<OwnedFd>,
    out: Vec<u8>,
    complaint: Vec<u8>,
}

impl Talk {
    fn with(child: &mut Child, told: Vec<u8>) -> io::Result<Self> {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        let talk = Self {
            input: child.stdin.take(),
            told,
            told_so_far: 0,
            from_out: child.stdout.take(),
            from_err: child.stderr.take(),
            ended: pid.and_then(|pid| pidfd_open(pid, PidfdFlags::empty()).ok()),
            out: Vec::new(),
            complaint: Vec::new(),
        };
        let pipes = [
            talk.input.as_ref().map(AsFd::as_fd),
            talk.from_out.as_ref().map(AsFd::as_fd),
            talk.from_err.as_ref().map(AsFd::as_fd),
        ];
        for pipe in pipes.into_iter().flatten() {
            fcntl_setfl(pipe, fcntl_getfl(pipe)? | OFlags::NONBLOCK)?;
        }
        Ok(talk)
    }

    /// Sleeps until a pipe is ready, the program ends or `nap` is over, then serves the pipes.
    fn wait(&mut self, nap: Duration) -> io::Result<()> {
        let mut fds = Vec::with_capacity(4);
        fds.extend(
            self.input
                .as_ref()
                .map(|pipe| PollFd::new(pipe, PollFlags::OUT)),
        );
        fds.extend(
            self.from_out
                .as_ref()
                .map(|pipe| PollFd::new(pipe, PollFlags::IN)),
        );
        fds.extend(
            self.from_err
                .as_ref()
                .map(|pipe| PollFd::new(pipe, PollFlags::IN)),
        );
        fds.extend(
            self.ended
                .as_ref()
                .map(|ended| PollFd::new(ended, PollFlags::IN)),
        );
        // With its end to wake us, only a cancel needs us to look in between.
        let nap = if self.ended.is_some() {
            LONGEST_NAP
        } else {
            nap
        };
        let nap = Timespec::try_from(nap).map_err(io::Error::other)?;
        match poll(&mut fds, Some(&nap)) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
        drop(fds);
        self.serve()
    }

    /// Moves what can be moved now, a little of each pipe at a time.
    fn serve(&mut self) -> io::Result<()> {
        if let Some(input) = &mut self.input {
            let left = self.told.get(self.told_so_far..).unwrap_or_default();
            match if left.is_empty() {
                Ok(0)
            } else {
                input.write(left)
            } {
                // All is told, or it stopped listening, which is its right.
                Ok(0) => self.input = None,
                Ok(n) => self.told_so_far += n,
                Err(error) if again(&error) => {}
                Err(_) => self.input = None,
            }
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

    /// Reads what is left, once the program has ended.
    fn rest(&mut self) -> io::Result<()> {
        self.input = None;
        loop {
            let before = (self.out.len(), self.complaint.len());
            self.serve()?;
            if before == (self.out.len(), self.complaint.len()) {
                return Ok(());
            }
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        // It may have been a password. The hint keeps the write from being optimised away.
        self.told.fill(0);
        std::hint::black_box(&self.told);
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
pub struct Running(pub Child);

impl Running {
    /// Asks it to end, with all it started, and waits for that no longer than `patience`.
    fn ask_to_end(&mut self, patience: Duration) {
        let begun = Instant::now();
        let mut asked = false;
        while begun.elapsed() < patience && matches!(self.0.try_wait(), Ok(None)) {
            // Not once it was waited for, as in `end`.
            if !asked && let Some(group) = i32::try_from(self.0.id()).ok().and_then(Pid::from_raw) {
                let _ = kill_process_group(group, Signal::TERM);
                asked = true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Kills it with all it started and waits for it, so nothing is left behind.
    pub fn end(&mut self) {
        // Not once it was waited for: its number may belong to someone else by then.
        if let Ok(None) = self.0.try_wait()
            && let Some(group) = i32::try_from(self.0.id()).ok().and_then(Pid::from_raw)
        {
            // It may have ended by itself in the meantime, which is what was wanted.
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::sys;

    fn sh(script: &str) -> Tool {
        Tools::system().tool("sh").unwrap().args(["-c", script])
    }

    #[test]
    fn it_says_what_the_program_said() {
        let answer = sh("cat; echo no >&2; exit 3").input("yes").run().unwrap();
        assert_eq!(
            (answer.text().as_str(), answer.status.code()),
            ("yes", Some(3))
        );
        assert_eq!(answer.or_complaint().unwrap_err().to_string(), "no");
    }

    #[test]
    fn a_confined_program_changes_only_what_it_may() {
        let folder = std::env::temp_dir().join(format!("maia-confined-{}", std::process::id()));
        let (mine, other) = (folder.join("mine"), folder.join("other"));
        fs::create_dir_all(&mine).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("kept"), "kept").unwrap();
        let script = |folder: &Path| {
            let at = folder.display();
            format!(
                "cd '{at}' && cat ../other/kept && echo new > made && mv made moved && rm moved"
            )
        };
        let run = |at: &Path| {
            let tool = sh(&script(at)).confined([&mine], Sockets::None);
            tool.run().unwrap()
        };
        let answer = run(&mine);
        assert!(answer.ok(), "{answer:?}");
        assert_eq!(answer.text(), "kept", "it still reads");
        assert!(
            sh(&script(&other)).run().unwrap().ok(),
            "without it, it could"
        );
        if sys::confine::has_landlock() {
            assert!(!run(&other).ok());
            let kept = other.join("kept");
            let at = kept.display();
            let harm = format!("echo gone > '{at}'; rm -f '{at}'; : > '{at}'");
            drop(sh(&harm).confined([&mine], Sockets::None).run().unwrap());
            assert_eq!(fs::read_to_string(&kept).unwrap(), "kept");
        }
        let gone = sh("true")
            .confined([folder.join("nowhere")], Sockets::None)
            .run();
        assert!(
            gone.is_err() || !sys::confine::has_landlock(),
            "a wrong folder is no silent hole"
        );
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_program_in_a_jail_of_its_own_is_known() {
        let folder = std::env::temp_dir().join(format!("maia-jail-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for name in ["firejail", "ffmpeg"] {
            fs::write(folder.join(name), "").unwrap();
        }
        std::os::unix::fs::symlink("firejail", folder.join("ffplay")).unwrap();
        assert!(shuts_itself_in(&folder.join("ffplay")));
        assert!(shuts_itself_in(Path::new("/snap/bin/ffmpeg")));
        assert!(!shuts_itself_in(&folder.join("ffmpeg")));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_confined_program_reaches_nobody() {
        let Ok(bash) = Tools::system().tool("bash") else {
            return;
        };
        drop(bash);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let call = || {
            let bash = Tools::system().tool("bash").unwrap();
            bash.args(["-c", &format!("exec 3<>/dev/tcp/127.0.0.1/{port}")])
        };
        assert!(call().run().unwrap().ok(), "without it, it could");
        for sockets in [Sockets::None, Sockets::Own, Sockets::Local] {
            assert!(!call().confined(NOWHERE, sockets).run().unwrap().ok());
        }
    }

    #[test]
    fn a_confined_program_does_not_get_at_the_desktop() {
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixListener};
        // Perl, for a shell cannot do it.
        let Ok(perl) = Tools::system().tool("perl") else {
            return;
        };
        drop(perl);
        let name = format!("maia-desktop-{}", std::process::id());
        let path = std::env::temp_dir().join(&name);
        let _ = fs::remove_file(&path);
        let _by_path = UnixListener::bind(&path).unwrap();
        let address = SocketAddr::from_abstract_name(&name).unwrap();
        let _by_name = UnixListener::bind_addr(&address).unwrap();
        let connects = |address: &str, confined: Option<Sockets>| {
            let script = "use Socket; socket(my $s, AF_UNIX, SOCK_STREAM, 0) or exit 1; \
                          my $at = $ARGV[0]; $at =~ s/^@/\\0/; \
                          connect($s, pack('S a*', AF_UNIX, $at)) or exit 1;";
            let mut perl = Tools::system().tool("perl").unwrap();
            perl = perl.args(["-e", script, address]);
            if let Some(sockets) = confined {
                perl = perl.confined(NOWHERE, sockets);
            }
            perl.run().unwrap().ok()
        };
        let (path_name, name) = (path.to_str().unwrap(), format!("@{name}"));
        for address in [path_name, &name] {
            assert!(connects(address, None), "without it, it could: {address}");
            for sockets in [Sockets::None, Sockets::Own] {
                assert!(!connects(address, Some(sockets)), "{address} {sockets:?}");
            }
        }
        assert!(connects(path_name, Some(Sockets::Local)), "sound needs it");
        if sys::confine::keeps_to_own_names() {
            assert!(!connects(&name, Some(Sockets::Local)));
        }
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn it_has_no_terminal_to_ask_on() {
        let answer = sh("cat /proc/self/stat").run().unwrap().text();
        let after = answer.rsplit_once(") ").unwrap().1;
        let fields: Vec<&str> = after.split(' ').collect();
        let (session, terminal) = (fields[3], fields[4]);
        assert_eq!((terminal, session), ("0", fields[2]), "{answer}");
        let ours = fs::read_to_string("/proc/self/stat").unwrap();
        assert_ne!(
            ours.rsplit_once(") ").unwrap().1.split(' ').nth(3),
            Some(session)
        );
    }

    #[test]
    fn it_reads_an_open_file_from_where_that_stands() {
        use std::io::Seek;
        let path = std::env::temp_dir().join(format!("maia-tool-input-{}", std::process::id()));
        fs::write(&path, "not this\nbut this").unwrap();
        let mut file = File::open(&path).unwrap();
        fs::remove_file(&path).unwrap();
        file.seek(io::SeekFrom::Start(9)).unwrap();
        assert_eq!(sh("cat").input_file(file).run().unwrap().text(), "but this");
    }

    #[test]
    fn neither_time_nor_output_is_without_end() {
        let begun = Instant::now();
        let slow = sh("sleep 20")
            .timeout(Duration::from_millis(50))
            .run()
            .unwrap_err();
        assert_eq!(slow.kind(), io::ErrorKind::TimedOut);
        let long = sh("exec yes").most_output(10_000).run().unwrap_err();
        assert_eq!(long.kind(), io::ErrorKind::FileTooLarge);
        assert!(begun.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn long_talks_both_ways_do_not_lock_up() {
        let long = vec![b'x'; 3 << 20];
        let answer = sh("cat; head -c 300000 /dev/zero >&2")
            .input(long.clone())
            .run()
            .unwrap();
        assert!(answer.out == long);
        assert_eq!(answer.complaint.len(), LAST_WORDS);
        assert!(
            sh("exit 0").input(long).run().unwrap().ok(),
            "not listening is no failure"
        );
    }

    #[test]
    fn a_child_left_behind_does_not_hold_us() {
        let begun = Instant::now();
        let answer = sh("sleep 3 & echo done").run().unwrap();
        assert_eq!(answer.text(), "done\n");
        assert!(begun.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_cancelled_program_ends_at_once() {
        let cancel = Cancel::new();
        let ours = cancel.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let run = move || tx.send(sh("sleep 20").cancel(&ours).run()).unwrap();
        crate::work::start("test", run);
        std::thread::sleep(Duration::from_millis(30));
        cancel.cancel();
        assert_eq!(
            answer.recv().unwrap().unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn a_program_stopped_gently_can_clean_up_but_not_stay() {
        let lock = std::env::temp_dir().join(format!("maia-gently-{}", std::process::id()));
        fs::write(&lock, "").unwrap();
        let script = format!(
            "trap 'rm \"{}\"; exit' TERM; while :; do sleep 0.01; done",
            lock.display()
        );
        let stopped = |script: &str| {
            sh(script)
                .timeout(Duration::from_millis(100))
                .gently(Duration::from_millis(500))
                .run()
        };
        assert_eq!(
            stopped(&script).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert!(!lock.exists(), "it had the time to take its lock away");
        let begun = Instant::now();
        assert!(stopped("trap '' TERM; while :; do sleep 0.01; done").is_err());
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "one that will not end is killed"
        );
    }

    #[test]
    fn a_dropped_program_is_gone() {
        let running = sh("sleep 20")
            .start(Stdio::null(), Stdio::null(), Stdio::null())
            .unwrap();
        let process = format!("/proc/{}", running.0.id());
        assert!(Path::new(&process).exists());
        drop(running);
        assert!(!Path::new(&process).exists());
    }

    #[test]
    fn stand_ins_hide_the_system() {
        let nothing = std::env::temp_dir().join("maia-no-such-tools");
        assert!(!Tools::stand_ins(&nothing).have("sh"));
        assert!(Tools::system().have("sh"));
        assert!(!Tools::system().have("./sh") && !Tools::stand_ins(&nothing).have("bin/sh"));
        assert!(
            Tools::stand_ins(&nothing).have("/bin/sh"),
            "a full path is itself"
        );
        assert!(Tools::system().find_trusted("sh").is_some());
        assert_eq!(Tools::system().find_trusted("/bin/sh"), None);
        assert!(Tool::program(Path::new("/bin/sh")).is_ok());
        assert!(Tool::program(Path::new("sh")).is_err());
        let missing = Tools::system().tool("no-such-program").unwrap_err();
        assert_eq!(missing.to_string(), "no-such-program is not installed");
    }
}
