//! Pictures that move: GIF, APNG and animated WebP.
//!
//! A thread of its own puts the frames together, makes them as large as they are shown and
//! hands them over a few ahead of their time. While all of them fit a few dozen megabytes they
//! are kept and go round from memory; a longer animation is read again each time round, with no
//! more than the next frames in memory. Nothing runs while it is paused or out of sight.

mod frames;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use maia_base::{Wake, files, work};

use crate::pixels::{Pixels, number};
use frames::Frames;

/// What the frames of one animation may take in memory when nobody says otherwise. Most are
/// smaller; the others are read again each time round.
pub const USUAL_BUDGET: usize = 64 << 20;
/// Frames are made no larger than this on a side.
const LARGEST_SIDE: u32 = 2048;
/// The largest file that is played: it is in memory for as long as it plays.
const LARGEST_FILE: u64 = 256 << 20;
/// Frames made ahead of the one that is shown.
const AHEAD: usize = 2;
/// Later than this, it was hidden or the computer slept: it goes on from now, and does not
/// hurry after the time that has passed.
const LATE: Duration = Duration::from_millis(250);

/// Whether pictures with this extension can move.
pub fn may_move(extension: &str) -> bool {
    ["gif", "png", "apng", "webp"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// How long a frame is shown. Very short ones, often 0 for "as fast as you can", get a tenth of
/// a second, as in browsers.
fn shown_for(milliseconds: u32) -> Duration {
    Duration::from_millis(u64::from(if milliseconds < 20 {
        100
    } else {
        milliseconds
    }))
}

/// A frame as it is to be shown.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Another number for every one that was made: with the same number come the same pixels.
    pub id: u64,
    /// The whole picture as it is at this time.
    pub pixels: Pixels,
    /// How large the original is.
    pub size: [u32; 2],
}

/// A frame that is here.
#[derive(Clone, Debug)]
struct Kept {
    id: u64,
    pixels: Pixels,
    delay: Duration,
}

/// What the thread sends.
enum News {
    Size([u32; 2]),
    Frame(Pixels, Duration),
    /// That was the last frame. It plays so many times, or for ever.
    All(Option<u32>),
}

/// What is to be played, for the thread, and again when it is started once more.
#[derive(Clone, Debug)]
struct Order {
    path: PathBuf,
    side: u32,
    budget: usize,
    wake: Wake,
}

/// One animation that plays. No method of it blocks.
#[derive(Debug)]
pub struct Animation {
    order: Order,
    news: Option<Receiver<News>>,
    /// Set while the next frame is waited for: the thread wakes the interface only then.
    awaited: Arc<AtomicBool>,
    size: [u32; 2],
    /// All of them, or when it is read again each time round, the one shown and the next ones.
    frames: VecDeque<Kept>,
    bytes: usize,
    memory: Memory,
    plays: Option<u32>,
    played: u32,
    at: usize,
    /// When the next frame is due.
    due: Option<Instant>,
    state: State,
}

/// Where the frames come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Memory {
    /// From the thread, and they are kept.
    Filling,
    /// They are all here.
    Whole,
    /// From the thread, and each goes when it was shown.
    Passing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Playing,
    Paused,
    /// It played as often as it says.
    Over,
}

impl Animation {
    /// Begins to read the picture at `path`, for a place of `side` pixels, with at most `budget`
    /// bytes of frames kept.
    pub fn new(path: &Path, side: u32, budget: usize, wake: Wake) -> Self {
        Self::begin(Order {
            path: path.to_owned(),
            side: side.clamp(1, LARGEST_SIDE),
            budget,
            wake,
        })
    }

    fn begin(order: Order) -> Self {
        let (sender, news) = sync_channel(AHEAD);
        let awaited = Arc::new(AtomicBool::new(true));
        let (task, flag) = (order.clone(), Arc::clone(&awaited));
        work::start("animation", move || {
            send_frames(&task, &sender, &flag);
        });
        Self {
            order,
            news: Some(news),
            awaited,
            size: [0; 2],
            frames: VecDeque::new(),
            bytes: 0,
            memory: Memory::Filling,
            plays: None,
            played: 0,
            at: 0,
            due: None,
            state: State::Playing,
        }
    }

    /// Whether its frames are large enough for a place of `side` pixels. When not, it has to be
    /// read anew.
    pub fn fits(&self, side: u32) -> bool {
        let [width, height] = self.size;
        side.min(LARGEST_SIDE) <= self.order.side || width.max(height) <= self.order.side
    }

    /// Whether it plays: it is neither paused nor over.
    pub fn is_playing(&self) -> bool {
        self.state == State::Playing
    }

    /// Stops it, or lets it go on; from the start when it was over.
    pub fn toggle(&mut self) {
        self.due = None;
        match self.state {
            State::Playing => self.state = State::Paused,
            State::Paused => self.state = State::Playing,
            State::Over if self.memory == Memory::Passing => {
                *self = Self::begin(self.order.clone());
            }
            State::Over => {
                (self.at, self.played) = (0, 0);
                self.state = State::Playing;
            }
        }
    }

    /// The frame to show at `now`, None until it is known that the picture moves at all.
    /// `seen` is false while it is covered or out of sight: it stands still then.
    pub fn frame(&mut self, now: Instant, seen: bool) -> Option<Frame> {
        self.take_news();
        if !self.moves() {
            self.await_news();
        }
        if !self.moves() {
            return None;
        }
        if !seen || self.state != State::Playing {
            self.due = None;
        } else if self.due.is_some_and(|due| now >= due) {
            if self.step() || self.wait_and_step() {
                let due = self.due.filter(|due| now - *due <= LATE).unwrap_or(now);
                self.due = Some(due + self.delay());
            }
        } else if self.due.is_none() {
            self.due = Some(now + self.delay());
        }
        let shown = self.frames.get(self.at)?;
        Some(Frame {
            id: shown.id,
            pixels: shown.pixels.clone(),
            size: self.size,
        })
    }

    /// After what time `frame` has something new. None when nothing is to be waited for: it
    /// does not play, or the next frame is not made yet and wakes the interface once it is.
    pub fn next_in(&self, now: Instant) -> Option<Duration> {
        let due = self.due?.saturating_duration_since(now);
        (self.is_playing() && !due.is_zero()).then_some(due)
    }

    /// Whether there is more than one frame. Another picture is no matter for this.
    fn moves(&self) -> bool {
        self.frames.len() > 1 || self.memory == Memory::Passing
    }

    fn delay(&self) -> Duration {
        let shown = self.frames.get(self.at);
        shown.map_or(shown_for(0), |frame| frame.delay)
    }

    /// Takes what the thread has sent, but no more frames than are needed soon, so that it gets
    /// no further ahead either.
    fn take_news(&mut self) {
        while self.frames.len() <= self.at + AHEAD {
            let Some(news) = &self.news else {
                return;
            };
            match news.try_recv() {
                Ok(News::Size(size)) => self.size = size,
                Ok(News::Frame(pixels, delay)) => {
                    self.bytes += pixels.bytes();
                    self.frames.push_back(Kept {
                        id: number(),
                        pixels,
                        delay,
                    });
                    if self.memory == Memory::Filling && self.bytes > self.order.budget {
                        self.memory = Memory::Passing;
                        self.frames.drain(..self.at);
                        self.at = 0;
                    }
                }
                Ok(News::All(plays)) => {
                    (self.memory, self.plays) = (Memory::Whole, plays);
                    if self.frames.len() < 2 {
                        self.frames.clear();
                    }
                    self.news = None;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.news = None,
            }
        }
    }

    /// Asks to be woken for the next frame, and looks once more: it may just have come.
    fn await_news(&mut self) {
        if self.news.is_some() {
            self.awaited.store(true, Ordering::Release);
            self.take_news();
        }
    }

    fn wait_and_step(&mut self) -> bool {
        if self.state != State::Playing {
            return false;
        }
        self.await_news();
        self.step()
    }

    /// Goes to the next frame. False when it is not there yet, or there is none.
    fn step(&mut self) -> bool {
        let last = self.at + 1 >= self.frames.len();
        match self.memory {
            Memory::Passing if !last => {
                self.frames.pop_front();
            }
            Memory::Filling | Memory::Whole if !last => self.at += 1,
            Memory::Passing | Memory::Filling if self.news.is_some() => return false,
            Memory::Whole if self.plays.is_none_or(|plays| self.played + 1 < plays) => {
                self.played += 1;
                self.at = 0;
            }
            _ => {
                self.state = State::Over;
                self.due = None;
                return false;
            }
        }
        self.take_news();
        true
    }
}

/// Sends the frames once when all are kept, and otherwise as often as the animation plays.
/// None when nobody takes them any more, or there is nothing to send.
fn send_frames(order: &Order, sender: &SyncSender<News>, awaited: &AtomicBool) -> Option<()> {
    let send = |news| {
        sender.send(news).ok()?;
        if awaited.swap(false, Ordering::AcqRel) {
            order.wake.wake();
        }
        Some(())
    };
    let bytes = read(&order.path)?;
    let (mut kept, mut rounds) = (0, 0);
    loop {
        let mut frames = Frames::open(&bytes)?;
        if rounds == 0 {
            send(News::Size(frames.size()))?;
        }
        while let Some(milliseconds) = frames.advance() {
            let pixels = frames.shown(order.side)?;
            if rounds == 0 {
                kept += pixels.bytes();
            }
            send(News::Frame(pixels, shown_for(milliseconds)))?;
        }
        rounds += 1;
        if kept <= order.budget {
            return send(News::All(frames.plays()));
        }
        if frames.plays().is_some_and(|plays| rounds >= plays) {
            return Some(());
        }
    }
}

/// The whole file, unless its first part shows that it cannot be one that moves: most pictures
/// that are asked for do not.
fn read(path: &Path) -> Option<Vec<u8>> {
    let mut file: File = files::open_plain(path)?;
    let length = file.metadata().ok()?.len();
    let mut bytes = vec![];
    file.by_ref().take(64 << 10).read_to_end(&mut bytes).ok()?;
    if length > LARGEST_FILE || !frames::can_move(&bytes) {
        return None;
    }
    bytes.reserve_exact(length.saturating_sub(bytes.len() as u64) as usize + 1);
    file.take(LARGEST_FILE).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
