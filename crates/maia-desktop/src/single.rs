//! One Maia per desktop session: a later launch hands its folders to the window that is
//! already open, which shows them as new tabs, and exits.
//!
//! The first launch listens at a place that only this person's programs reach. A request is records of `kind\0value\0`, so any file name works, and a kind that one side does
//! not know yet is passed over.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use maia_base::names::from_bytes;
use maia_base::{Wake, work};

use crate::place::{Folders, Session};
use crate::sys::door;

/// The longest either side waits for the other. Only a stopped or frozen program takes longer.
pub(crate) const PATIENCE: Duration = Duration::from_secs(2);
/// The longest request: some thousand of the longest paths.
pub(crate) const LONGEST: usize = 4 << 20;
/// Requests waiting for the window. It takes them as fast as it draws, so more than these mean
/// that it does not run any more, and the asker is told no.
const MOST_WAITING: usize = 64;
/// The longest activation token kept. They are some dozen letters.
const LONGEST_TOKEN: usize = 512;

/// What the window is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Show these folders (and files, in their folder) as new tabs.
    Open(Vec<PathBuf>),
    /// Launched without paths: bring the window forward.
    Focus,
    /// Show these in their folders, selected ("Show in folder" from another application).
    Show(Vec<PathBuf>),
    /// Show these files' properties.
    Properties(Vec<PathBuf>),
}

/// A request from a later launch or another application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// What to do.
    pub ask: Ask,
    /// The token with which the desktop lets the window come forward, when the asker had one.
    pub token: Option<String>,
}

impl Request {
    /// What a launch with these paths asks: to show them, or without any to come forward.
    pub fn launch(paths: Vec<PathBuf>, token: Option<String>) -> Self {
        let ask = if paths.is_empty() {
            Ask::Focus
        } else {
            Ask::Open(paths)
        };
        Self { ask, token }
    }

    fn encode(&self) -> Vec<u8> {
        let mut message = Vec::new();
        let mut record = |kind: &[u8], value: &[u8]| {
            for part in [kind, value] {
                message.extend_from_slice(part);
                message.push(0);
            }
        };
        if let Some(token) = &self.token {
            record(b"token", token.as_bytes());
        }
        let (kind, paths) = match &self.ask {
            Ask::Focus => {
                record(b"focus", b"");
                return message;
            }
            Ask::Open(paths) => (b"open".as_slice(), paths),
            Ask::Show(paths) => (b"show".as_slice(), paths),
            Ask::Properties(paths) => (b"props".as_slice(), paths),
        };
        for path in paths {
            record(kind, path.as_os_str().as_encoded_bytes());
        }
        message
    }

    fn decode(message: &[u8]) -> Option<Self> {
        let mut parts = message.split(|&byte| byte == 0);
        let (mut token, mut paths) = (None, Vec::new());
        // The kind of the paths: one request carries one.
        let mut of: fn(Vec<PathBuf>) -> Ask = Ask::Open;
        let mut focus = false;
        while let Some(kind) = parts.next() {
            if kind.is_empty() {
                continue;
            }
            let value = parts.next()?;
            match kind {
                b"open" => of = Ask::Open,
                b"show" => of = Ask::Show,
                b"props" => of = Ask::Properties,
                b"focus" => {
                    focus = true;
                    continue;
                }
                b"token" => {
                    token = clean_token(&String::from_utf8_lossy(value));
                    continue;
                }
                _ => continue,
            }
            paths.push(PathBuf::from(from_bytes(value.to_vec())));
        }
        // Whoever asks has another working folder than the window.
        paths.retain(|path| path.is_absolute());
        let ask = match paths.is_empty() {
            false => of(paths),
            true if focus => Ask::Focus,
            true => return None,
        };
        Some(Self { ask, token })
    }
}

/// An activation token as it came from outside, when it can be one.
pub fn clean_token(token: &str) -> Option<String> {
    let fits = (1..=LONGEST_TOKEN).contains(&token.len());
    (fits
        && token
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' '))
    .then(|| token.to_owned())
}

/// Where requests for the window go in: from later launches and from the desktop.
#[derive(Clone, Debug)]
pub struct Door {
    requests: SyncSender<Request>,
    wake: Wake,
}

impl Door {
    /// A door, and what comes through it for the window to take.
    pub fn new(wake: Wake) -> (Self, Receiver<Request>) {
        let (requests, taken) = sync_channel(MOST_WAITING);
        (Self { requests, wake }, taken)
    }

    /// Hands `request` to the window; false when it is closing or takes nothing any more.
    pub fn hand(&self, request: Request) -> bool {
        let taken = self.requests.try_send(request).is_ok();
        if taken {
            self.wake.wake();
        }
        taken
    }
}

/// Where the one Maia of this session listens: one per display, so two sessions of one person
/// are apart.
pub fn socket_path(folders: &Folders, session: &Session) -> PathBuf {
    door::place(folders, session)
}

/// Hands `request` to the Maia listening at `socket`. True when it took it.
pub fn forward(socket: &Path, request: &Request) -> bool {
    door::say(socket, &request.encode()).unwrap_or(false)
}

/// What a launch turned out to be.
#[derive(Debug)]
pub enum Launch {
    /// The first of this session.
    First(Listener),
    /// Another Maia took the request; there is nothing left to do.
    Handed,
    /// Neither: another Maia is there and does not answer, or the socket cannot be made.
    /// A window can open all the same, but later launches will not find it.
    Alone,
}

/// The right to be the one Maia of this session. It ends when this is dropped.
#[derive(Debug)]
pub struct Listener(door::Listener);

/// Hands `request` to the Maia of this session, or becomes it.
pub fn launch(socket: &Path, request: &Request) -> Launch {
    let until = Instant::now() + PATIENCE;
    loop {
        if forward(socket, request) {
            return Launch::Handed;
        }
        match claim(socket) {
            Ok(Some(listener)) => return Launch::First(listener),
            // Another one is just starting: it has the lock, and will listen in a moment.
            Ok(None) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) | Err(_) => return Launch::Alone,
        }
    }
}

/// Becomes the one that listens at `socket`; `None` while another does.
pub fn claim(socket: &Path) -> io::Result<Option<Listener>> {
    Ok(door::claim(socket)?.map(Listener))
}

impl Listener {
    /// Answers later launches on a thread of its own for as long as the window takes requests.
    pub fn serve(self, door: Door) {
        work::start("later launches", move || {
            self.0.answer(|message| {
                Request::decode(message).is_some_and(|request| door.hand(request))
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    fn asked(ask: Ask) -> Request {
        Request { ask, token: None }
    }

    /// Where a session of a test's own listens.
    fn place(name: &str) -> PathBuf {
        let mut session = Session::bare();
        session.display_name = format!("{name}{}", std::process::id());
        let folder = folder(name);
        // The path of a socket may be a hundred letters long, and the folder has most of them.
        let folders = Folders {
            runtime: Some(folder.clone()),
            ..Folders::below(&folder)
        };
        socket_path(&folders, &session)
    }

    #[test]
    fn any_name_and_token_comes_through() {
        let strange = std::env::temp_dir().join("a\n\u{e9} b");
        let paths = vec![strange, std::env::temp_dir()];
        for ask in [
            Ask::Open(paths.clone()),
            Ask::Show(paths.clone()),
            Ask::Properties(paths),
            Ask::Focus,
        ] {
            let request = Request {
                ask,
                token: Some("a-token_TIME123".into()),
            };
            assert_eq!(Request::decode(&request.encode()), Some(request));
        }
        assert_eq!(Request::decode(b""), None);
        assert_eq!(Request::decode(b"open\0"), None);
        assert_eq!(Request::decode(b"open\0relative\0"), None);
        assert_eq!(
            Request::decode(b"new\0x\0focus\0\0"),
            Some(asked(Ask::Focus))
        );
        assert_eq!(clean_token("a\nb"), None);
        assert_eq!(clean_token(&"x".repeat(5000)), None);
    }

    #[test]
    fn the_second_launch_reaches_the_first() {
        let socket = place("single");
        let request = asked(Ask::Open(vec![std::env::temp_dir()]));
        assert!(!forward(&socket, &request), "nobody is there yet");
        let Launch::First(listener) = launch(&socket, &request) else {
            panic!("the first launch is the first");
        };
        assert!(claim(&socket).unwrap().is_none());
        let (door, requests) = Door::new(Wake::none());
        listener.serve(door);
        assert!(matches!(launch(&socket, &request), Launch::Handed));
        assert_eq!(requests.recv_timeout(PATIENCE).unwrap(), request);
        assert!(forward(&socket, &asked(Ask::Focus)));
        drop(requests);
        assert!(
            !forward(&socket, &request),
            "a closing window takes nothing"
        );
    }

    #[test]
    fn of_many_launches_at_once_one_is_first() {
        let socket = place("race");
        let (done, results) = std::sync::mpsc::channel();
        for _ in 0..12 {
            let (socket, done) = (socket.clone(), done.clone());
            work::start("launch", move || {
                let kind = match launch(&socket, &asked(Ask::Focus)) {
                    Launch::First(listener) => {
                        let (door, requests) = Door::new(Wake::none());
                        listener.serve(door);
                        for _ in 0..11 {
                            requests.recv_timeout(PATIENCE).unwrap();
                        }
                        "first"
                    }
                    Launch::Handed => "handed",
                    Launch::Alone => "alone",
                };
                done.send(kind).unwrap();
            });
        }
        drop(done);
        let mut kinds: Vec<_> = results.iter().collect();
        kinds.sort_unstable();
        assert_eq!(kinds.iter().filter(|kind| **kind == "first").count(), 1);
        assert_eq!(kinds.iter().filter(|kind| **kind == "handed").count(), 11);
    }
}
