//! A program on a terminal of its own, and the thread that listens to it. The thread puts what
//! the program prints on the [`Screen`], so the interface only takes a view of it, and sends
//! what the program did not take at once.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::{Running, Tool};
use maia_base::work::{self, lock};
use rustix::event::{EventfdFlags, PollFd, PollFlags, eventfd, poll};
use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, kill_process_group, pidfd_open};
use rustix::pty::{OpenptFlags, grantpt, ioctl_tiocgptpeer, openpt, ptsname, unlockpt};
use rustix::termios::{
    InputModes, OptionalActions, Winsize, tcgetattr, tcgetpgrp, tcsetattr, tcsetwinsize,
};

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
struct Shared {
    /// Our end of the terminal.
    terminal: OwnedFd,
    emulator: Mutex<Emulator>,
    /// How many wait for the screen while output streams in. The thread lets them go first: a
    /// lock alone would go to whoever is quick, which is the thread that just let go of it.
    waiting: AtomicUsize,
    input: Mutex<Input>,
    /// Readable when the thread has something to look at besides the terminal.
    bell: OwnedFd,
    closing: AtomicBool,
    /// The screen changed since it was looked at. A burst of output wakes the interface once.
    fresh: AtomicBool,
    /// It is shown: only then does output wake the interface.
    shown: AtomicBool,
    ended: AtomicBool,
    wake: Wake,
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
    fn send(&mut self, terminal: &OwnedFd) -> bool {
        while !self.left().is_empty() {
            match rustix::io::write(terminal, self.left()) {
                Ok(count) if count > 0 => self.sent += count,
                Err(Errno::INTR) => {}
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
    process: Option<Running>,
    pid: u32,
}

impl Pty {
    /// Starts `tool` on a new terminal of `size`. `wake` is called when there is something new
    /// to draw, once until the screen was looked at, and when the program ended.
    pub fn start(tool: Tool, size: Size, wake: Wake) -> io::Result<Self> {
        let size = size.sane();
        let (ours, theirs) = open()?;
        // Its line editing has to know that a character can be several bytes.
        if let Ok(mut modes) = tcgetattr(&theirs) {
            modes.input_modes |= InputModes::IUTF8;
            // Without it a deleted letter leaves half of itself, which is no reason to fail.
            let _ = tcsetattr(&theirs, OptionalActions::Now, &modes);
        }
        set_size(&ours, size)?;
        fcntl_setfl(&ours, fcntl_getfl(&ours)? | OFlags::NONBLOCK)?;
        let shared = Arc::new(Shared {
            terminal: ours,
            emulator: Mutex::new(Emulator::new(size)),
            waiting: AtomicUsize::new(0),
            input: Mutex::default(),
            bell: eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?,
            closing: AtomicBool::new(false),
            fresh: AtomicBool::new(false),
            shown: AtomicBool::new(true),
            ended: AtomicBool::new(false),
            wake,
        });
        // The size is asked of the terminal; variables would keep saying the first one.
        let process = tool
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .without_env("COLUMNS")
            .without_env("LINES")
            .start_in_terminal(theirs)?;
        let pid = process.child.id();
        let listener = Arc::clone(&shared);
        let end = group(pid).and_then(|pid| pidfd_open(pid, PidfdFlags::empty()).ok());
        let pty = Self {
            shared,
            process: Some(process),
            pid,
        };
        work::start("terminal", move || listener.listen(end.as_ref()))
            .ok_or_else(|| io::Error::other("no thread to read the terminal with"))?;
        Ok(pty)
    }

    /// Does something with the screen. Output waits meanwhile, so it should be quick.
    pub fn screen<R>(&self, look: impl FnOnce(&mut Screen) -> R) -> R {
        self.shared.waiting.fetch_add(1, Ordering::AcqRel);
        let mut emulator = lock(&self.shared.emulator);
        self.shared.waiting.fetch_sub(1, Ordering::AcqRel);
        look(&mut emulator.screen)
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
        let _ = set_size(&self.shared.terminal, size);
    }

    /// The process on the terminal.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Whether the shell waits at its prompt: none of its programs is in the foreground.
    pub fn is_idle(&self) -> bool {
        !self.has_ended() && tcgetpgrp(&self.shared.terminal).ok() == group(self.pid)
    }

    /// The folder the process is in.
    pub fn folder(&self) -> Option<PathBuf> {
        std::fs::read_link(folder_link(self.pid)).ok()
    }

    /// What a thread needs to send input when the shell waits for some.
    pub(crate) fn prompt(&self) -> Prompt {
        Prompt {
            shared: Arc::clone(&self.shared),
            pid: self.pid,
        }
    }
}

/// The prompt of a shell, for threads that outlive the call they were started in.
#[derive(Debug)]
pub(crate) struct Prompt {
    shared: Arc<Shared>,
    pid: u32,
}

impl Prompt {
    /// Whether the shell waits for a command.
    pub(crate) fn is_idle(&self) -> bool {
        tcgetpgrp(&self.shared.terminal).ok() == group(self.pid)
    }

    /// Whether the shell is in this folder, by whatever path.
    pub(crate) fn is_in(&self, folder: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        let here = std::fs::metadata(folder_link(self.pid));
        let there = std::fs::metadata(folder);
        matches!((here, there), (Ok(here), Ok(there)) if (here.dev(), here.ino()) == (there.dev(), there.ino()))
    }

    pub(crate) fn send(&self, bytes: &[u8]) -> bool {
        self.shared.send(bytes)
    }
}

/// Where the system says which folder a process is in.
pub(crate) fn folder_link(pid: u32) -> PathBuf {
    PathBuf::from(format!("/proc/{pid}/cwd"))
}

/// The number of a process, as that of the group it leads.
fn group(pid: u32) -> Option<Pid> {
    i32::try_from(pid).ok().and_then(Pid::from_raw)
}

/// Both ends of a new terminal: ours, and the one for programs.
fn open() -> io::Result<(OwnedFd, OwnedFd)> {
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    let ours = openpt(flags)?;
    grantpt(&ours)?;
    unlockpt(&ours)?;
    // By name only where the kernel cannot open it from our end: a name is looked up in our
    // own `/dev/pts`, which in a container may be another one.
    let theirs = ioctl_tiocgptpeer(&ours, flags).or_else(|_| {
        let name = ptsname(&ours, Vec::new())?;
        rustix::fs::open(
            name,
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
    })?;
    Ok((ours, theirs))
}

fn set_size(terminal: &OwnedFd, size: Size) -> io::Result<()> {
    let size = Winsize {
        ws_row: size.rows,
        ws_col: size.columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    Ok(tcsetwinsize(terminal, size)?)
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
    fn send(&self, bytes: &[u8]) -> bool {
        let mut input = lock(&self.input);
        if input.left().len() + bytes.len() > WAITING_INPUT {
            return false;
        }
        input.bytes.extend_from_slice(bytes);
        let some_left = input.send(&self.terminal);
        drop(input);
        if some_left {
            // The thread waits for the terminal to take more.
            self.ring();
        }
        true
    }

    fn ring(&self) {
        // It can only fail when it rings already.
        let _ = rustix::io::write(&self.bell, &1_u64.to_ne_bytes());
    }

    /// The thread: reads until the program ends or the terminal is closed.
    fn listen(&self, process: Option<&OwnedFd>) {
        let mut buffer = vec![0; READ];
        while let Ok(ended) = self.wait(process) {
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
    fn wait(&self, process: Option<&OwnedFd>) -> io::Result<bool> {
        let mut events = PollFlags::IN;
        if !lock(&self.input).left().is_empty() {
            events |= PollFlags::OUT;
        }
        let mut waits = vec![
            PollFd::new(&self.terminal, events),
            PollFd::new(&self.bell, PollFlags::IN),
        ];
        waits.extend(process.map(|process| PollFd::new(process, PollFlags::IN)));
        match poll(&mut waits, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
        let happened = |index: usize| {
            waits
                .get(index)
                .is_some_and(|wait| !wait.revents().is_empty())
        };
        if happened(1) {
            // Quiet again. It is read whole, so it never blocks and never fails while it rings.
            let _ = rustix::io::read(&self.bell, &mut [0; 8]);
        }
        lock(&self.input).send(&self.terminal);
        Ok(happened(2))
    }

    /// Reads what there is, once, and puts it on the screen.
    fn hear(&self, buffer: &mut [u8]) -> Heard {
        let count = match rustix::io::read(self.terminal.as_fd(), &mut *buffer) {
            Ok(0) => return Heard::End,
            Ok(count) => count,
            Err(Errno::AGAIN | Errno::INTR) => return Heard::Nothing,
            Err(_) => return Heard::End,
        };
        let mut rest = buffer.get(..count).unwrap_or_default();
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
        self.shared.ring();
        let Some(process) = self.process.take() else {
            return;
        };
        hang_up(&self.shared.terminal, process);
    }
}

/// Tells the shell and the program in the foreground that their terminal closed. The system does
/// so too, but only once no thread holds our end any more. A shell takes a moment to go, so it is
/// waited for on a thread, and killed when it does not.
fn hang_up(terminal: &OwnedFd, mut process: Running) {
    if !matches!(process.child.try_wait(), Ok(None)) {
        return;
    }
    let groups = [tcgetpgrp(terminal).ok(), group(process.child.id())];
    for group in groups.into_iter().flatten() {
        // It may have ended by itself in the meantime.
        let _ = kill_process_group(group, Signal::HUP);
    }
    work::start("terminal end", move || {
        const NAP: Duration = Duration::from_millis(20);
        let mut waited = Duration::ZERO;
        while waited < PATIENCE && matches!(process.child.try_wait(), Ok(None)) {
            std::thread::sleep(NAP);
            waited += NAP;
        }
        // Dropped, it is killed if it is still there.
        drop(process);
    });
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
