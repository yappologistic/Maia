//! Plays a film or music in the window: `ffmpeg` reads the file, for its pictures and for its
//! sound, which `ffplay` plays.
//!
//! Nothing runs while it is paused. Pictures that nobody looks at are not made either: when none
//! is taken for a while, `ffmpeg` is ended, and it starts again where the film is by then.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Sockets;
use maia_base::Wake;
use maia_base::pipes::{self, Ending, Listener};
use maia_base::tool::{NOWHERE, Running, Tools};
use maia_base::work::{Cancel, CancelOnDrop, lock, start};

use super::{Probe, address};
use crate::pixels::{PIXEL, Pixels};

/// Pictures that wait to be taken. The interface draws the latest: a second one lies there while
/// it is busy.
const AHEAD: usize = 2;
/// After so long without anyone taking a picture, none are made.
const UNSEEN: Duration = Duration::from_secs(1);
/// How often a thread that waits for a program looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(25);
/// This close to the end, playing begins again at the start.
const END: f64 = 0.05;

/// Plays one file. Every method returns at once.
#[derive(Debug)]
pub struct Player {
    path: PathBuf,
    tools: Tools,
    wake: Wake,
    duration: f64,
    size: Option<[u32; 2]>,
    has_sound: bool,
    muted: bool,
    /// Where it stood when it was last started or stopped, and since when it plays.
    from: f64,
    since: Option<Instant>,
    film: Option<Film>,
    sound: Option<Sound>,
}

impl Player {
    /// For a file that `probe` was found out about. Its pictures come at most `most_width`
    /// pixels wide.
    pub fn new(path: &Path, probe: &Probe, most_width: u32, tools: &Tools, wake: Wake) -> Self {
        // Halves of a pixel do not exist, and many films have colours for pairs only.
        let size = probe.video.map(|[width, height]| {
            let across = width.min(most_width.max(64));
            let down = u64::from(height) * u64::from(across) / u64::from(width.max(1));
            [across.max(2) & !1, down.clamp(2, 8192) as u32 & !1]
        });
        Self {
            path: path.to_owned(),
            tools: tools.clone(),
            wake,
            duration: probe.duration,
            size,
            has_sound: probe.audio,
            muted: false,
            from: 0.0,
            since: None,
            film: None,
            sound: None,
        }
    }

    /// How long it is, in seconds. 0 when that is not known.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// The size of its pictures, when it has any.
    pub fn size(&self) -> Option<[u32; 2]> {
        self.size
    }

    /// Whether it plays now.
    pub fn is_playing(&self) -> bool {
        self.since.is_some()
    }

    /// Whether its sound is off.
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Where it is, in seconds.
    pub fn position(&self) -> f64 {
        let played = self
            .since
            .map_or(0.0, |since| since.elapsed().as_secs_f64());
        self.within(self.from + played)
    }

    fn within(&self, position: f64) -> f64 {
        let end = if self.duration > 0.0 {
            self.duration
        } else {
            f64::MAX
        };
        position.clamp(0.0, end)
    }

    /// Plays from where it is, or from the start when it is at its end.
    pub fn play(&mut self) {
        if self.is_playing() {
            return;
        }
        if self.duration > 0.0 && self.from >= self.duration - END {
            self.from = 0.0;
        }
        self.since = Some(Instant::now());
        self.film = self.film_from(self.from);
        if self.has_sound && !self.muted {
            self.sound = Sound::start(self, self.from);
        }
    }

    fn film_from(&self, from: f64) -> Option<Film> {
        Film::start(self, self.size?, from)
    }

    /// Stops where it is.
    pub fn pause(&mut self) {
        self.from = self.position();
        self.since = None;
        self.film = None;
        self.sound = None;
    }

    /// Plays or pauses.
    pub fn toggle(&mut self) {
        if self.is_playing() {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Goes to a place, in seconds, and goes on playing if it did.
    pub fn seek(&mut self, position: f64) {
        let played = self.is_playing();
        self.pause();
        self.from = self.within(position);
        if played {
            self.play();
        }
    }

    /// Turns the sound off or on. The pictures go on.
    pub fn set_muted(&mut self, muted: bool) {
        if self.muted == muted {
            return;
        }
        self.muted = muted;
        self.sound = None;
        if self.is_playing() && self.has_sound && !muted {
            self.sound = Sound::start(self, self.position());
        }
    }

    /// The latest picture, when a new one has come. To be asked for on every frame that shows
    /// the film: this is also what notices its end, and that someone is looking.
    pub fn frame(&mut self) -> Option<Pixels> {
        let since = self.since?;
        let ended = match (&self.film, &self.sound) {
            (Some(film), _) => film.has_ended(),
            (None, Some(sound)) => sound.has_ended(),
            (None, None) => true,
        };
        // Of what does not say how long it is, only the program knows when it is over. A film
        // may be a little longer than it says, and its last pictures are wanted.
        let over = self.duration > 0.0 && self.position() >= self.duration - 0.01;
        if ended && (over || self.duration <= 0.0 && since.elapsed() > LOOK) {
            let last = self.film.as_ref().and_then(Film::latest);
            self.pause();
            self.from = self.duration.max(self.from);
            return last;
        }
        if self.film.as_ref().is_some_and(Film::is_asleep) {
            self.film = self.film_from(self.position());
        }
        self.film.as_ref()?.latest()
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        let film = self.film.as_ref();
        film.map_or(0, |film| lock(&film.shared.frames).ready.len())
    }
}

/// `ffmpeg` and the thread that reads from it. Dropping this ends both.
#[derive(Debug)]
struct Film {
    shared: Arc<FilmState>,
    _stop: CancelOnDrop,
}

#[derive(Debug)]
struct FilmState {
    frames: Mutex<Frames>,
    ended: AtomicBool,
    asleep: AtomicBool,
}

#[derive(Debug)]
struct Frames {
    ready: VecDeque<Pixels>,
    looked: Instant,
}

impl Film {
    fn start(player: &Player, size: [u32; 2], from: f64) -> Option<Self> {
        let shared = Arc::new(FilmState {
            frames: Mutex::new(Frames {
                ready: VecDeque::with_capacity(AHEAD),
                looked: Instant::now(),
            }),
            ended: AtomicBool::new(false),
            asleep: AtomicBool::new(false),
        });
        let [width, height] = size;
        let tool = player
            .tools
            .tool("ffmpeg")
            .ok()?
            .args(["-nostdin", "-loglevel", "error", "-ss", &format!("{from:.3}")])
            // As fast as it plays and no faster.
            .args(["-re", "-i"])
            .arg(address(&player.path))
            .args(["-an", "-vf", &format!("scale={width}:{height}")])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .confined(NOWHERE, Sockets::None);
        let cancel = Cancel::new();
        let (state, wake, stop) = (Arc::clone(&shared), player.wake.clone(), cancel.clone());
        // It is started on the thread that reads: it would end with any other that did.
        start("film", move || {
            if let Ok(program) = tool.start(Stdio::null(), Stdio::piped(), Stdio::null()) {
                state.read(program, size, &stop, &wake);
            }
            if !stop.is_cancelled() {
                state.ended.store(true, Ordering::Release);
                wake.wake();
            }
        })?;
        Some(Self {
            shared,
            _stop: CancelOnDrop(cancel),
        })
    }

    fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire) && !self.is_asleep()
    }

    fn is_asleep(&self) -> bool {
        self.shared.asleep.load(Ordering::Acquire)
    }

    /// The newest picture that waits. Older ones are too late to be shown.
    fn latest(&self) -> Option<Pixels> {
        let mut frames = lock(&self.shared.frames);
        frames.looked = Instant::now();
        let latest = frames.ready.pop_back();
        frames.ready.clear();
        latest
    }
}

impl FilmState {
    fn read(&self, mut program: Running, size: [u32; 2], stop: &Cancel, wake: &Wake) {
        let pipe = program.child.stdout.take().map(Listener::new);
        let Some(Ok(mut pipe)) = pipe else {
            return;
        };
        let mut ending = Ending::of(&program.child);
        let [width, height] = size;
        let bytes = width as usize * height as usize * PIXEL;
        // Pictures are read into those that were shown before. One more than are held at once.
        let mut buffers: VecDeque<Arc<[u8]>> =
            (0..AHEAD + 2).map(|_| vec![0; bytes].into()).collect();
        loop {
            let mut buffer = match buffers.pop_front() {
                Some(buffer) if Arc::strong_count(&buffer) == 1 => buffer,
                // The interface still holds it.
                _ => vec![0; bytes].into(),
            };
            let Some(room) = Arc::get_mut(&mut buffer) else {
                return;
            };
            if !matches!(fill(&mut pipe, &mut ending, room, stop), Ok(true)) {
                return;
            }
            buffers.push_back(Arc::clone(&buffer));
            let Some(picture) = Pixels::new(width, height, buffer) else {
                return;
            };
            let mut frames = lock(&self.frames);
            if frames.looked.elapsed() > UNSEEN {
                self.asleep.store(true, Ordering::Release);
                return;
            }
            if frames.ready.len() == AHEAD {
                frames.ready.pop_front();
            }
            frames.ready.push_back(picture);
            drop(frames);
            wake.wake();
        }
    }
}

/// Fills `room` from the pipe. False at its end, and when it is no longer wanted.
fn fill(
    pipe: &mut Listener,
    ending: &mut Ending,
    room: &mut [u8],
    stop: &Cancel,
) -> io::Result<bool> {
    let mut filled = 0;
    while let Some(rest) = room.get_mut(filled..).filter(|rest| !rest.is_empty()) {
        if stop.is_cancelled() {
            return Ok(false);
        }
        match pipe.read(rest) {
            Ok(0) => return Ok(false),
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                pipes::wait(None, [&*pipe], ending, LOOK)?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// `ffplay`, the `ffmpeg` that reads the file for it, and the thread that waits for them. Dropping
/// this ends all.
///
/// Whoever plays sound needs the servers of this computer, and can reach those that start programs
/// as well. So the file, which may be made to take over its reader, is read by one that reaches
/// nobody, and the other gets plain samples.
#[derive(Debug)]
struct Sound {
    ended: Arc<AtomicBool>,
    _stop: CancelOnDrop,
}

impl Sound {
    fn start(player: &Player, from: f64) -> Option<Self> {
        let reader = player
            .tools
            .tool("ffmpeg")
            .ok()?
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-ss",
                &format!("{from:.3}"),
            ])
            .arg("-i")
            .arg(address(&player.path))
            .args(["-vn", "-ac", "2", "-c:a", "pcm_s16le", "-f", "wav", "-"])
            .confined(NOWHERE, Sockets::None);
        let speaker = player
            .tools
            .tool("ffplay")
            .ok()?
            .args(["-nodisp", "-autoexit", "-loglevel", "error"])
            // Nothing but samples, whatever is sent, so there is nothing to wait and look for.
            .args(["-probesize", "32", "-analyzeduration", "0"])
            .args(["-f", "wav", "-acodec", "pcm_s16le", "-i", "-"])
            .confined(NOWHERE, Sockets::Local);
        let ended = Arc::new(AtomicBool::new(false));
        let cancel = Cancel::new();
        let (over, stop, wake) = (Arc::clone(&ended), cancel.clone(), player.wake.clone());
        start("sound", move || {
            let reader = reader.start(Stdio::null(), Stdio::piped(), Stdio::null());
            let program = reader.and_then(|mut reader| {
                let samples = reader
                    .child
                    .stdout
                    .take()
                    .map_or_else(Stdio::null, Stdio::from);
                let program = speaker.start(samples, Stdio::null(), Stdio::null())?;
                Ok((reader, program))
            });
            if let Ok((_reader, mut program)) = program {
                while !stop.is_cancelled() && matches!(program.child.try_wait(), Ok(None)) {
                    std::thread::sleep(LOOK);
                }
            }
            over.store(true, Ordering::Release);
            wake.wake();
        })?;
        Some(Self {
            ended,
            _stop: CancelOnDrop(cancel),
        })
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }
}
