//! What a running git prints, read while it runs.

use std::io::{self, Read};
use std::process::Stdio;
use std::time::Duration;

use maia_base::pipes::{Ending, Listener, wait};
use maia_base::tool::{Running, Tool};

use crate::repository::odd;

/// How soon a reader sees that it is no longer wanted.
const GLANCE: Duration = Duration::from_millis(50);
/// The most that is read at once.
const CHUNK: usize = 64 << 10;
/// The words of a git that failed, for a message.
const MOST_COMPLAINT: usize = 4 << 10;

/// A git that runs. Dropping this ends it.
#[derive(Debug)]
pub(crate) struct Stream {
    running: Running,
    out: Listener,
    /// `None` once it is closed.
    errors: Option<Listener>,
    complaint: Vec<u8>,
    ending: Ending,
    /// It runs no more, and what it said last may still be there to read.
    has_ended: bool,
}

/// What came of listening to a [`Stream`] for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// It said something.
    More,
    /// It said nothing yet.
    Nothing,
    /// It has said all.
    End,
}

impl Stream {
    pub(crate) fn start(tool: Tool) -> io::Result<Self> {
        let mut running = tool.start(Stdio::null(), Stdio::piped(), Stdio::piped())?;
        let out = running.child.stdout.take();
        let errors = running.child.stderr.take();
        Ok(Self {
            out: Listener::new(out.ok_or_else(|| odd("git gave no output"))?)?,
            errors: errors.map(Listener::new).transpose()?,
            complaint: Vec::new(),
            ending: Ending::of(&running.child),
            has_ended: false,
            running,
        })
    }

    /// Adds what it says to `into`. Waits a moment when that is nothing.
    pub(crate) fn read(&mut self, into: &mut Vec<u8>) -> io::Result<Heard> {
        let before = into.len();
        into.resize(before + CHUNK, 0);
        let read = self.out.read(into.get_mut(before..).unwrap_or_default());
        into.truncate(before + read.as_ref().map_or(0, |&n| n));
        match read {
            Ok(0) => Ok(Heard::End),
            Ok(_) => Ok(Heard::More),
            // Something it started may hold the pipe open for as long as it likes.
            Err(error) if is_silence(&error) && self.has_ended => Ok(Heard::End),
            Err(error) if is_silence(&error) => {
                self.wait()?;
                Ok(Heard::Nothing)
            }
            Err(error) => Err(error),
        }
    }

    fn wait(&mut self) -> io::Result<()> {
        let listeners = [&self.out].into_iter().chain(&self.errors);
        wait(None, listeners, &mut self.ending, GLANCE)?;
        self.has_ended = self.running.child.try_wait()?.is_some();
        self.hear_complaint()
    }

    /// Reads what it complains about, and passes over what is too long, so that it never waits
    /// for us.
    fn hear_complaint(&mut self) -> io::Result<()> {
        let mut chunk = [0; MOST_COMPLAINT];
        while let Some(errors) = &mut self.errors {
            match errors.read(&mut chunk) {
                Ok(0) => self.errors = None,
                Ok(read) => {
                    let room = MOST_COMPLAINT.saturating_sub(self.complaint.len());
                    let kept = chunk.get(..read.min(room)).unwrap_or_default();
                    self.complaint.extend_from_slice(kept);
                }
                Err(error) if is_silence(&error) => break,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// After its last word: whether that was all, or it stopped at something.
    pub(crate) fn end(&mut self) -> io::Result<()> {
        while !self.has_ended {
            // Its output is closed, and would wake us at once every time.
            wait(None, &self.errors, &mut self.ending, GLANCE)?;
            self.has_ended = self.running.child.try_wait()?.is_some();
            self.hear_complaint()?;
        }
        self.hear_complaint()?;
        if self.running.child.wait()?.success() {
            return Ok(());
        }
        let complaint = String::from_utf8_lossy(&self.complaint);
        Err(io::Error::other(crate::words::explain(&complaint)))
    }
}

fn is_silence(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}
