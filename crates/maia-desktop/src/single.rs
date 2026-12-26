//! One Maia per desktop session: a later launch hands its folders to the window that is
//! already open, which shows them as new tabs, and exits.
//!
//! The first launch holds a lock for as long as it runs and listens on a socket beside it. A
//! request is records of `kind\0value\0`, so any file name works, and a kind that one side does
//! not know yet is passed over.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use maia_base::{Wake, work};
use rustix::fs::{FlockOperation, flock};
use rustix::net::SocketAddrUnix;

use crate::place::{Folders, Session};
use crate::socket::{is_ours, reach, read_all};

/// The longest either side waits for the other. Only a stopped or frozen program takes longer.
const PATIENCE: Duration = Duration::from_secs(2);
/// The longest request: some thousand of the longest paths.
const LONGEST: usize = 4 << 20;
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
            record(kind, path.as_os_str().as_bytes());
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
            paths.push(PathBuf::from(OsStr::from_bytes(value)));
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

/// The socket of this session: one per display, so two sessions of one person are apart.
pub fn socket_path(folders: &Folders, session: &Session) -> PathBuf {
    let user = rustix::process::getuid().as_raw();
    let display = session.display_name.replace('/', "_");
    // Without a runtime folder, one of the person's own: /tmp is everybody's.
    let folder = match &folders.runtime {
        Some(runtime) => runtime.clone(),
        None => folders.state.join("maia"),
    };
    folder.join(format!("maia-{user}-{display}.sock"))
}

/// Hands `request` to the Maia listening at `socket`. True when it took it.
pub fn forward(socket: &Path, request: &Request) -> bool {
    let answer = || -> io::Result<bool> {
        let stream = reach(&SocketAddrUnix::new(socket)?, PATIENCE)?;
        // Another user's program at that place gets nothing.
        if !is_ours(&stream) {
            return Ok(false);
        }
        (&stream).write_all(&request.encode())?;
        stream.shutdown(Shutdown::Write)?;
        Ok(read_all(&stream, 16, Instant::now() + PATIENCE)? == b"ok")
    };
    answer().unwrap_or(false)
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
pub struct Listener {
    listener: UnixListener,
    _lock: File,
}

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

/// Becomes the one that listens at `socket`; `None` while another does. The lock goes with
/// the process that holds it, so a socket found while holding it was left by a crash.
pub fn claim(socket: &Path) -> io::Result<Option<Listener>> {
    if let Some(folder) = socket.parent() {
        fs::create_dir_all(folder)?;
    }
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(socket.with_extension("lock"))?;
    match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    // A version that knows no lock may listen there.
    if reach(&SocketAddrUnix::new(socket)?, PATIENCE).is_ok() {
        return Ok(None);
    }
    match fs::remove_file(socket) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
    Ok(Some(Listener {
        listener,
        _lock: lock,
    }))
}

impl Listener {
    /// Answers later launches on a thread of its own for as long as the window takes requests.
    pub fn serve(self, door: Door) {
        work::start("later launches", move || {
            loop {
                match self.listener.accept() {
                    // A client that did not finish its request is no reason to stop.
                    Ok((stream, _)) => drop(answer(&stream, &door)),
                    // Out of descriptors, most likely: not a loop to spin in.
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        });
    }
}

fn answer(stream: &UnixStream, door: &Door) -> io::Result<()> {
    if !is_ours(stream) {
        return Ok(());
    }
    stream.set_write_timeout(Some(PATIENCE))?;
    let message = read_all(stream, LONGEST, Instant::now() + PATIENCE)?;
    let taken = Request::decode(&message).is_some_and(|request| door.hand(request));
    (&*stream).write_all(if taken { b"ok" } else { b"no" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::testing::{folder, until};
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn asked(ask: Ask) -> Request {
        Request { ask, token: None }
    }

    #[test]
    fn any_name_and_token_comes_through() {
        let strange = PathBuf::from(OsString::from_vec(b"/a\n\xff b".to_vec()));
        let paths = vec![strange, "/focus".into()];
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
        let socket = folder("single").join("deep/maia.sock");
        let request = asked(Ask::Open(vec!["/tmp".into()]));
        assert!(!forward(&socket, &request), "nobody is there yet");
        let Launch::First(listener) = launch(&socket, &request) else {
            panic!("the first launch is the first");
        };
        assert!(claim(&socket).unwrap().is_none());
        let mode = fs::metadata(&socket).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let (door, requests) = Door::new(Wake::none());
        listener.serve(door);
        assert!(matches!(launch(&socket, &request), Launch::Handed));
        assert_eq!(requests.recv_timeout(PATIENCE).unwrap(), request);
        // One that says nothing is given up, and does not keep the next one out.
        let silent = UnixStream::connect(&socket).unwrap();
        (&silent).write_all(b"open\0/x").unwrap();
        drop(silent);
        assert!(forward(&socket, &asked(Ask::Focus)));
        drop(requests);
        assert!(
            !forward(&socket, &request),
            "a closing window takes nothing"
        );
    }

    #[test]
    fn a_socket_left_by_a_crash_is_replaced() {
        let socket = folder("crashed").join("maia.sock");
        drop(UnixListener::bind(&socket).unwrap());
        assert!(socket.exists());
        let first = claim(&socket).unwrap().unwrap();
        assert!(claim(&socket).unwrap().is_none(), "the lock is held");
        drop(first);
        // The child of another test, just born, may hold it for a moment longer.
        until("it is free", || claim(&socket).unwrap().is_some());
    }

    #[test]
    fn of_many_launches_at_once_one_is_first() {
        let socket = folder("race").join("maia.sock");
        drop(UnixListener::bind(&socket).unwrap());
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

    #[test]
    fn without_a_runtime_folder_the_socket_is_in_the_home() {
        let mut folders = Folders::below(Path::new("/f"));
        let mut session = Session::bare();
        let with = socket_path(&folders, &session);
        assert!(with.starts_with("/f/run") && with.to_string_lossy().ends_with("-wayland-0.sock"));
        session.display_name = ":1".into();
        assert_ne!(socket_path(&folders, &session), with);
        folders.runtime = None;
        assert!(socket_path(&folders, &session).starts_with("/f/home/.local/state/maia"));
    }
}
