//! A program on a terminal of its own, and the thread that listens to it. The thread puts what
//! the program prints on the [`Screen`], so the interface only takes a view of it, and sends
//! what the program did not take at once.

use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::terminal::Terminal;
use maia_base::tool::Tool;
use maia_base::work::{self, lock};
use maia_base::{InFront, Wake};

use crate::emulator::Emulator;
use crate::screen::{Screen, Size};

/// Bytes read from the program at once.
const READ: usize = 64 << 10;

/// How long what was read is put on the screen before the interface can have it again. Text takes
/// far less; a program that clears the screen with every two bytes takes a hundred times as long.
const TURN: Duration = Duration::from_micros(500);

/// Bytes put on the screen between two looks at the time.
const PIECE: usize = 256;

/// Bytes waiting for a program that does not read them. A paste larger than this is refused.
const WAITING_INPUT: usize = 16 << 20;

/// How long a shell may take to end once its terminal closed.
const PATIENCE: Duration = Duration::from_secs(2);

/// What the thread and the interface share.
#[derive(Debug)]
pub(crate) struct Shared {
    terminal: Terminal,
    emulator: Mutex<Emulator>,
    /// How many wait for the screen while output streams in. The thread lets them go first: a
    /// lock alone would go to whoever is quick, which is the thread that just let go of it.
    waiting: AtomicUsize,
    input: Mutex<Input>,
    closing: AtomicBool,
    /// The screen changed since it was looked at. A burst of output wakes the interface once.
    fresh: AtomicBool,
    /// It is shown: only then does output wake the interface.
    shown: AtomicBool,
    ended: AtomicBool,
    wake: Wake,
    /// All it printed, as it came.
    #[cfg(test)]
    heard: Mutex<Vec<u8>>,
}

/// Input the program did not take yet.
#[derive(Debug, Default)]
struct Input {
    bytes: Vec<u8>,
    /// How many of them were sent.
    sent: usize,
}

impl Input {
    fn left(&self) -> &[u8] {
        self.bytes.get(self.sent..).unwrap_or_default()
    }

    /// Sends what the terminal takes now. Whether some is left.
    fn send(&mut self, terminal: &Terminal) -> bool {
        while !self.left().is_empty() {
            match terminal.write(self.left()) {
                Ok(count) if count > 0 => self.sent += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                _ => return true,
            }
        }
        *self = Self::default();
        false
    }
}

/// A program on a terminal of its own. Dropping it hangs the program up.
#[derive(Debug)]
pub struct Pty {
    shared: Arc<Shared>,
}

impl Pty {
    /// Starts `tool` on a new terminal of `size`. `wake` is called when there is something new
    /// to draw, once until the screen was looked at, and when the program ended.
    pub fn start(tool: Tool, size: Size, wake: Wake) -> io::Result<Self> {
        let size = size.sane();
        // The size is asked of the terminal; variables would keep saying the first one.
        let tool = tool
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .without_env("COLUMNS")
            .without_env("LINES");
        let shared = Arc::new(Shared {
            terminal: Terminal::start(tool, size.columns, size.rows)?,
            emulator: Mutex::new(Emulator::new(size)),
            waiting: AtomicUsize::new(0),
            input: Mutex::default(),
            closing: AtomicBool::new(false),
            fresh: AtomicBool::new(false),
            shown: AtomicBool::new(true),
            ended: AtomicBool::new(false),
            wake,
            #[cfg(test)]
            heard: Mutex::default(),
        });
        let listener = Arc::clone(&shared);
        let pty = Self { shared };
        work::start("terminal", move || listener.listen())
            .ok_or_else(|| io::Error::other("no thread to read the terminal with"))?;
        Ok(pty)
    }

    /// Does something with the screen. Output waits meanwhile, so it should be quick.
    pub fn screen<R>(&self, look: impl FnOnce(&mut Screen) -> R) -> R {
        self.shared.screen(look)
    }

    /// What it printed last, with what is not seen in it.
    #[cfg(test)]
    pub(crate) fn heard(&self) -> String {
        let heard = lock(&self.shared.heard);
        let last = heard.len().saturating_sub(4096);
        String::from_utf8_lossy(&heard[last..])
            .escape_debug()
            .to_string()
    }

    /// Whether the screen changed since this was last asked. Output from now on wakes again, so
    /// this comes before the look at the screen.
    pub fn is_fresh(&self) -> bool {
        self.shared.fresh.swap(false, Ordering::AcqRel)
    }

    /// Says whether it is on display; if not, its output wakes nobody.
    pub fn set_shown(&self, shown: bool) {
        self.shared.shown.store(shown, Ordering::Release);
    }

    /// Whether the program ended.
    pub fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }

    /// Sends input, now or as soon as the program takes it. Refused as a whole, with `false`,
    /// when too much is waiting already: half a paste may be another command.
    pub fn send(&self, bytes: &[u8]) -> bool {
        self.shared.send(bytes)
    }

    /// Tells the screen and the program of another size.
    pub fn resize(&self, size: Size) {
        let size = size.sane();
        self.screen(|screen| screen.resize(size));
        // It only fails when the program is gone.
        let _ = self.shared.terminal.resize(size.columns, size.rows);
    }

    /// Whether the shell waits at its prompt: none of its programs is in the foreground.
    pub fn is_idle(&self) -> bool {
        self.shared.is_idle()
    }

    /// The folder the shell is in: the one its process is in, or where the system does not tell,
    /// the one it said last.
    pub fn folder(&self) -> Option<PathBuf> {
        self.shared.folder()
    }

    /// The folder its process is in, where the system tells.
    pub(crate) fn process_folder(&self) -> Option<PathBuf> {
        self.shared.terminal.folder()
    }

    /// The same for a thread that outlives this call.
    pub(crate) fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }
}

/// What a read came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    Something,
    Nothing,
    /// Every program closed the terminal.
    End,
}

impl Shared {
    /// Does something with the screen, before the thread puts more on it.
    fn screen<R>(&self, look: impl FnOnce(&mut Screen) -> R) -> R {
        self.waiting.fetch_add(1, Ordering::AcqRel);
        let mut emulator = lock(&self.emulator);
        self.waiting.fetch_sub(1, Ordering::AcqRel);
        look(&mut emulator.screen)
    }

    /// Whether the shell waits for a command.
    pub(crate) fn is_idle(&self) -> bool {
        !self.ended.load(Ordering::Acquire)
            && match self.terminal.in_front() {
                InFront::Itself => true,
                InFront::Another => false,
                InFront::Either => self.screen(|screen| screen.is_asked_by_ours()),
            }
    }

    /// The folder the shell is in.
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        let said = || self.screen(|screen| screen.folder().map(PathBuf::from));
        self.terminal.folder().or_else(said)
    }

    /// Sends input, or refuses all of it.
    pub(crate) fn send(&self, bytes: &[u8]) -> bool {
        let mut input = lock(&self.input);
        if input.left().len() + bytes.len() > WAITING_INPUT {
            return false;
        }
        input.bytes.extend_from_slice(bytes);
        let some_left = input.send(&self.terminal);
        drop(input);
        if some_left {
            // The thread waits for the terminal to take more.
            self.terminal.ring();
        }
        true
    }

    /// The thread: reads until the program ends or the terminal is closed.
    fn listen(&self) {
        let mut buffer = vec![0; READ];
        while let Ok(ended) = self.wait() {
            if self.closing.load(Ordering::Acquire) {
                return;
            }
            if self.hear(&mut buffer) == Heard::End {
                break;
            }
            if ended {
                // What it said last is still on the way, but programs it left in the background
                // may hold the terminal open for as long as they like.
                while self.hear(&mut buffer) == Heard::Something
                    && !self.closing.load(Ordering::Acquire)
                {}
                break;
            }
        }
        self.ended.store(true, Ordering::Release);
        self.wake.wake();
    }

    /// Sleeps until there is output, room for input, a bell, or the end of the process, which
    /// it tells.
    fn wait(&self) -> io::Result<bool> {
        let some_left = !lock(&self.input).left().is_empty();
        let ended = self.terminal.wait(some_left)?;
        lock(&self.input).send(&self.terminal);
        Ok(ended)
    }

    /// Reads what there is, once, and puts it on the screen.
    fn hear(&self, buffer: &mut [u8]) -> Heard {
        let count = match self.terminal.read(buffer) {
            Ok(count) if count > 0 => count,
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) =>
            {
                return Heard::Nothing;
            }
            _ => return Heard::End,
        };
        let mut rest = buffer.get(..count).unwrap_or_default();
        #[cfg(test)]
        lock(&self.heard).extend_from_slice(rest);
        while !rest.is_empty() {
            while self.waiting.load(Ordering::Acquire) > 0 {
                std::thread::yield_now();
            }
            let mut emulator = lock(&self.emulator);
            rest = feed_for(TURN, &mut emulator, rest);
            let replies = emulator.screen.take_replies();
            drop(emulator);
            if !replies.is_empty() {
                self.send(&replies);
            }
        }
        if !self.fresh.swap(true, Ordering::AcqRel) && self.shown.load(Ordering::Acquire) {
            self.wake.wake();
        }
        Heard::Something
    }
}

/// Puts `bytes` on the screen for as long as `turn`, but at least a piece of them. Returns those
/// that are left.
fn feed_for<'a>(turn: Duration, emulator: &mut Emulator, bytes: &'a [u8]) -> &'a [u8] {
    let begun = Instant::now();
    let mut rest = bytes;
    while !rest.is_empty() {
        let (piece, later) = rest.split_at(rest.len().min(PIECE));
        emulator.feed(piece);
        rest = later;
        if begun.elapsed() >= turn {
            break;
        }
    }
    rest
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        self.shared.terminal.ring();
        self.shared.terminal.close(PATIENCE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_leaves_the_screen_to_others_after_a_moment() {
        let size = Size {
            columns: 20,
            rows: 5,
        };
        let mut emulator = Emulator::new(size);
        let flood = b"\x1bc".repeat(PIECE);
        let left = feed_for(Duration::ZERO, &mut emulator, &flood);
        assert_eq!(left.len(), flood.len() - PIECE, "one piece at least");
        let left = feed_for(Duration::from_secs(60), &mut emulator, b"some text");
        assert_eq!(left.len(), 0, "all of it when there is time");
        assert_eq!(feed_for(Duration::ZERO, &mut emulator, b"").len(), 0);
    }
}
