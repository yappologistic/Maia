//! A program that works for a job: it stands still while the job is paused, ends when it is
//! cancelled, and what it says and reads tells how far it is.

use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::process::{ChildStdin, Stdio};
use std::time::Duration;

use maia_base::tool::{Running, Tool};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group};

use super::state::State;

/// How often it is looked at when it says nothing.
const NAP: Duration = Duration::from_millis(30);
/// What is kept of its complaints. The first say what went wrong; one that complains about each
/// of a million files is not listened to for longer.
const MOST_COMPLAINTS: usize = 16 << 10;
/// The longest line looked at: longer than any path.
const LONGEST_LINE: usize = 64 << 10;

/// Something a program said.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Said<'a> {
    /// A line of its output.
    Out(&'a [u8]),
    /// A line of its complaints.
    Complaint(&'a [u8]),
    /// The start of a complaint it has not finished yet: some name what they work on now, and
    /// end the line when they are done with it.
    Begun(&'a [u8]),
}

/// One run of a program for a job.
#[derive(Debug)]
pub(crate) struct Program<'a> {
    state: &'a State,
    tool: Tool,
    input: Option<fs::File>,
    /// Written to its input, which must have room for it at once: a password, not more.
    told: Vec<u8>,
    output: Option<fs::File>,
    /// What it reads counts as the job's bytes from the first number on, up to the second more.
    reads: Option<(u64, u64)>,
}

/// How it ended.
#[derive(Debug)]
pub(crate) struct Ended {
    pub(crate) ok: bool,
    /// What it complained about, without the lines its listener took.
    pub(crate) complaint: String,
}

impl<'a> Program<'a> {
    pub(crate) fn new(state: &'a State, tool: Tool) -> Self {
        Self {
            state,
            tool,
            input: None,
            told: Vec::new(),
            output: None,
            reads: None,
        }
    }

    pub(crate) fn input(mut self, file: fs::File) -> Self {
        self.input = Some(file);
        self
    }

    pub(crate) fn tell(mut self, bytes: Vec<u8>) -> Self {
        self.told = bytes;
        self
    }

    pub(crate) fn output(mut self, file: fs::File) -> Self {
        self.output = Some(file);
        self
    }

    pub(crate) fn reads(mut self, from: u64, most: u64) -> Self {
        self.reads = Some((from, most));
        self
    }

    /// Runs it to its end. `hear` gets what it says, and answers whether it understood a
    /// complaint, which then is not one.
    pub(crate) fn run(mut self, mut hear: impl FnMut(Said<'_>) -> bool) -> io::Result<Ended> {
        let input = match self.input.take() {
            Some(file) => file.into(),
            None => Stdio::piped(),
        };
        let output = match self.output.take() {
            Some(file) => file.into(),
            None => Stdio::piped(),
        };
        let mut running = self.tool.start(input, output, Stdio::piped())?;
        if let Some(input) = running.0.stdin.take() {
            tell(input, &mut self.told);
        }
        let mut out = running.0.stdout.take().map(Lines::new).transpose()?;
        let mut complaints = running.0.stderr.take().map(Lines::new).transpose()?;
        let mut kept = Vec::new();
        let mut complain = |said: Said<'_>, hear: &mut dyn FnMut(Said<'_>) -> bool| {
            if !hear(said)
                && let Said::Complaint(line) = said
                && kept.len() < MOST_COMPLAINTS
            {
                kept.extend_from_slice(line);
                kept.push(b'\n');
            }
        };
        let status = loop {
            wait(out.as_ref(), complaints.as_ref())?;
            // Looked at before the pipes are read, so that they hold all it said if it is over.
            let status = running.0.try_wait()?;
            if let Some(lines) = &mut out
                && lines.read(|line| complain(Said::Out(line), &mut hear))?
            {
                out = None;
            }
            if let Some(lines) = &mut complaints {
                let ended = lines.read(|line| complain(Said::Complaint(line), &mut hear))?;
                if ended {
                    complaints = None;
                } else if !lines.begun.is_empty() {
                    hear(Said::Begun(&lines.begun));
                }
            }
            if let Some(status) = status {
                break status;
            }
            if self.state.is_paused() {
                signal(&running, Signal::STOP);
                self.state.stop();
                signal(&running, Signal::CONT);
            }
            if self.state.cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if let Some((from, most)) = self.reads
                && let Some(read) = read_so_far(&running)
            {
                reached(self.state, from + read.min(most));
            }
            self.state.tick();
        };
        if let Some((from, most)) = self.reads
            && status.success()
        {
            reached(self.state, from + most);
        }
        Ok(Ended {
            ok: status.success(),
            complaint: String::from_utf8_lossy(&kept).into_owned(),
        })
    }
}

/// Never back: it may read less than was expected.
fn reached(state: &State, done: u64) {
    if done > state.bytes.get().done {
        state.bytes.set_done(done);
    }
}

fn tell(mut input: ChildStdin, told: &mut [u8]) {
    // One that does not listen says why it ended.
    let _ = input.write_all(told);
    // The hint keeps the write from being optimised away.
    told.fill(0);
    std::hint::black_box(&told);
}

fn signal(running: &Running, signal: Signal) {
    if let Some(group) = i32::try_from(running.0.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(group, signal);
    }
}

/// Bytes it has read, by all its threads.
fn read_so_far(running: &Running) -> Option<u64> {
    let counts = fs::read_to_string(format!("/proc/{}/io", running.0.id())).ok()?;
    let count = counts.lines().find_map(|line| line.strip_prefix("rchar: "));
    count?.trim().parse().ok()
}

/// Sleeps until one of the pipes has something to say, or for a nap.
fn wait(out: Option<&Lines<impl AsFd>>, complaints: Option<&Lines<impl AsFd>>) -> io::Result<()> {
    let out = out.map(|lines| PollFd::new(&lines.pipe, PollFlags::IN));
    let complaints = complaints.map(|lines| PollFd::new(&lines.pipe, PollFlags::IN));
    let mut pipes: Vec<PollFd<'_>> = out.into_iter().chain(complaints).collect();
    let nap = Timespec::try_from(NAP).map_err(io::Error::other)?;
    match poll(&mut pipes, Some(&nap)) {
        Ok(_) | Err(Errno::INTR) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// A pipe read by lines.
struct Lines<P> {
    pipe: P,
    /// The start of the line that is not over.
    begun: Vec<u8>,
}

impl<P: Read + AsFd> Lines<P> {
    fn new(pipe: P) -> io::Result<Self> {
        fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
        Ok(Self {
            pipe,
            begun: Vec::new(),
        })
    }

    /// Reads what is there now. True once the pipe is at its end, with the last line heard.
    fn read(&mut self, mut hear: impl FnMut(&[u8])) -> io::Result<bool> {
        /// So much at a time that a program that never stops talking can still be cancelled.
        const AT_ONCE: usize = 64;
        let mut chunk = [0; 8 << 10];
        for _ in 0..AT_ONCE {
            let read = match self.pipe.read(&mut chunk) {
                Ok(0) => {
                    if !self.begun.is_empty() {
                        hear(&self.begun);
                    }
                    return Ok(true);
                }
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            let mut rest = chunk.get(..read).unwrap_or_default();
            while let Some(end) = memchr::memchr(b'\n', rest) {
                let (line, after) = rest.split_at(end);
                if self.begun.is_empty() {
                    hear(line);
                } else {
                    self.begin(line);
                    hear(&self.begun);
                    self.begun.clear();
                }
                rest = after.get(1..).unwrap_or_default();
            }
            self.begin(rest);
        }
        Ok(false)
    }

    fn begin(&mut self, more: &[u8]) {
        let room = LONGEST_LINE.saturating_sub(self.begun.len());
        self.begun
            .extend_from_slice(more.get(..room).unwrap_or(more));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use maia_base::Wake;
    use maia_base::tool::Tools;
    use maia_base::work;

    use super::*;

    fn sh(script: &str) -> Tool {
        Tools::system().tool("sh").unwrap().args(["-c", script])
    }

    #[test]
    fn what_it_says_is_heard_by_lines() {
        let state = State::new(Wake::none());
        let script = "read x; echo out $x; printf 'a one\\nb' >&2; sleep 0.1; echo ad >&2; \
                      printf last >&2; exit 3";
        let (mut out, mut begun) = (Vec::new(), false);
        let program = Program::new(&state, sh(script)).tell(b"told\n".to_vec());
        let ended = program
            .run(|said| match said {
                Said::Out(line) => {
                    out.push(String::from_utf8_lossy(line).into_owned());
                    true
                }
                Said::Complaint(line) => line.starts_with(b"a "),
                Said::Begun(line) => {
                    begun |= line == b"b";
                    false
                }
            })
            .unwrap();
        assert_eq!((ended.ok, ended.complaint.as_str()), (false, "bad\nlast\n"));
        assert_eq!(out, ["out told"]);
        assert!(begun);
    }

    #[test]
    fn what_it_reads_moves_the_job() {
        let path = std::env::temp_dir().join(format!("maia-program-{}", std::process::id()));
        fs::write(&path, vec![0; 3 << 20]).unwrap();
        let state = State::new(Wake::none());
        let mut seen = 0;
        let tool = sh("exec cat \"$0\" - > /dev/null").arg(&path);
        // Its input ends only when ours does.
        let (reader, writer) = io::pipe().unwrap();
        let reader = fs::File::from(std::os::fd::OwnedFd::from(reader));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let begun = Instant::now();
                while seen < 3 << 20 && begun.elapsed() < Duration::from_secs(10) {
                    seen = state.bytes.get().done;
                    std::thread::sleep(Duration::from_millis(5));
                }
                drop(writer);
            });
            let program = Program::new(&state, tool).input(reader);
            assert!(program.reads(100, 4 << 20).run(|_| false).unwrap().ok);
        });
        fs::remove_file(path).unwrap();
        assert!(seen >= 3 << 20);
        assert_eq!(state.bytes.get().done, 100 + (4 << 20));
    }

    #[test]
    fn it_stands_still_with_the_job_and_ends_with_it() {
        let state = Arc::new(State::new(Wake::none()));
        let ours = Arc::clone(&state);
        let count = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&count);
        let (tx, ended) = std::sync::mpsc::channel();
        work::start("test", move || {
            let tool = sh("while :; do echo x; sleep 0.01; done");
            let run = Program::new(&ours, tool).run(|_| {
                counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                true
            });
            tx.send(run).unwrap();
        });
        let now = || count.load(std::sync::atomic::Ordering::Relaxed);
        crate::fixture::until("its first words", || now() > 2);
        state.pause(true);
        crate::fixture::until("the pause", || {
            matches!(state.progress().phase, crate::job::Phase::Paused)
        });
        let before = now();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(now(), before);
        state.pause(false);
        crate::fixture::until("more words", || now() > before + 2);
        state.cancel();
        let ended = ended.recv().unwrap();
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::Interrupted);
    }
}
