use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::uri;
use maia_base::work::lock;
use rustix::net::SocketAddrUnix;

use super::message::{Kind, Message, Parsed};
use super::value::Value;
use super::{DAEMON, message};
use crate::sys::socket::{reach, wait_until};

/// The longest a bus may take to greet us, and to take in what we send.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long a call waits when nothing says otherwise: services may have to be started first.
const ANSWER: Duration = Duration::from_secs(10);
/// Messages kept while an answer is waited for. More are dropped, as nobody would answer a
/// flood of them in time anyway.
const MOST_HELD: usize = 256;

/// Where the session bus is: what `DBUS_SESSION_BUS_ADDRESS` says, else the socket that
/// systemd puts in the runtime folder. `None` when the session has no bus.
pub(crate) fn session_address(variable: Option<&str>, runtime: Option<&Path>) -> Option<String> {
    if let Some(address) = variable.filter(|address| !address.trim().is_empty()) {
        return Some(address.to_owned());
    }
    let socket = runtime?.join("bus");
    socket
        .exists()
        .then(|| format!("unix:path={}", at(&socket)))
}

fn at(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    uri::escape(path.as_os_str().as_bytes())
}

/// Where the system's bus is: what `DBUS_SYSTEM_BUS_ADDRESS` says, else its usual places.
pub(crate) fn system_address(variable: Option<&str>) -> String {
    variable.filter(|address| !address.is_empty()).map_or_else(
        || "unix:path=/run/dbus/system_bus_socket;unix:path=/var/run/dbus/system_bus_socket".into(),
        str::to_owned,
    )
}

/// Why a call has no answer.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The bus or the service is gone, or took too long.
    Lost(io::Error),
    /// The service said no.
    Refused {
        /// The name of the error, `org.freedesktop.DBus.Error.UnknownMethod` and the like.
        name: String,
        /// What it says about it, for a person.
        words: String,
    },
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lost(error) => f.write_str(&maia_base::say::error(error)),
            Self::Refused { name, words } if words.is_empty() => f.write_str(name),
            Self::Refused { words, .. } => f.write_str(words),
        }
    }
}

/// How a well-known name is asked for. Never by waiting in line for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ownership {
    /// Taken over from an owner that lets it go, and kept.
    Kept,
    /// Only until another program wants it.
    UntilWanted,
}

/// The writing side of a connection. Clones write to the same one, from any thread.
#[derive(Clone, Debug)]
pub(crate) struct Voice(Arc<Mutex<Outgoing>>);

#[derive(Debug)]
struct Outgoing {
    stream: UnixStream,
    serial: u32,
}

impl Voice {
    /// Sends `message` and says under what number. An error means the connection is over: part
    /// of a message may have gone out.
    pub(crate) fn send(&self, message: &Message) -> io::Result<u32> {
        let mut out = lock(&self.0);
        out.serial = out.serial.wrapping_add(1).max(1);
        let serial = out.serial;
        let bytes = message
            .bytes(serial)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no such message"))?;
        let sent = out.stream.write_all(&bytes);
        if sent.is_err() {
            // Nothing can follow half a message. It may be closed already.
            let _ = out.stream.shutdown(Shutdown::Both);
        }
        sent.map(|()| serial)
    }

    /// Ends the connection; whoever listens on it hears that it is over.
    pub(crate) fn close(&self) {
        // It may be closed already.
        let _ = lock(&self.0).stream.shutdown(Shutdown::Both);
    }
}

/// A connection to a message bus, as this user.
#[derive(Debug)]
pub(crate) struct Bus {
    stream: UnixStream,
    voice: Voice,
    incoming: Vec<u8>,
    /// What came while an answer was waited for: the call the bus started us for can come
    /// before our name is confirmed.
    held: VecDeque<Message>,
}

impl Bus {
    /// Connects to the first of the addresses that answers (`unix:path=…`, `unix:abstract=…`,
    /// several with `;` between them).
    pub(crate) fn connect(address: &str) -> io::Result<Self> {
        let mut trouble = io::Error::new(io::ErrorKind::Unsupported, "no usable bus address");
        for one in address.split(';') {
            match socket_at(one).and_then(Self::greet) {
                Ok(bus) => return Ok(bus),
                Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
                Err(error) => trouble = error,
            }
        }
        Err(trouble)
    }

    fn greet(stream: UnixStream) -> io::Result<Self> {
        let mut bus = Self::over(stream)?;
        bus.authenticate()?;
        bus.ask(DAEMON, "Hello", &[])
            .map_err(|failure| match failure {
                Failure::Lost(error) => error,
                refused @ Failure::Refused { .. } => io::Error::other(refused.to_string()),
            })?;
        Ok(bus)
    }

    /// A connection over a socket whose other end is past the greeting.
    pub(super) fn over(stream: UnixStream) -> io::Result<Self> {
        stream.set_write_timeout(Some(PATIENCE))?;
        let outgoing = Outgoing {
            stream: stream.try_clone()?,
            serial: 0,
        };
        Ok(Self {
            stream,
            voice: Voice(Arc::new(Mutex::new(outgoing))),
            incoming: Vec::new(),
            held: VecDeque::new(),
        })
    }

    /// Says who we are; the kernel vouches for it.
    fn authenticate(&mut self) -> io::Result<()> {
        let user = rustix::process::getuid().as_raw().to_string();
        // It goes as the hexadecimal of its ASCII digits, which are all 0x3 and themselves.
        let user: String = user.chars().flat_map(|digit| ['3', digit]).collect();
        self.stream
            .write_all(format!("\0AUTH EXTERNAL {user}\r\n").as_bytes())?;
        let until = Instant::now() + PATIENCE;
        let mut line = Vec::new();
        // A byte at a time: what follows the line is already the first message.
        while !line.ends_with(b"\r\n") {
            if line.len() > 512 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut byte = [0];
            if !wait_until(&self.stream, until)? {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.read_exact(&mut byte)?;
            line.extend(byte);
        }
        if !line.starts_with(b"OK ") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.stream.write_all(b"BEGIN\r\n")
    }

    /// The writing side, for another thread to answer from.
    pub(crate) fn voice(&self) -> Voice {
        self.voice.clone()
    }

    /// Sends `message` without waiting for anything.
    pub(crate) fn send(&self, message: &Message) -> io::Result<u32> {
        self.voice.send(message)
    }

    /// Calls a method of `(name, path, interface)` and gives back the values of its answer.
    pub(crate) fn ask(
        &mut self,
        (name, path, interface): (&str, &str, &str),
        member: &str,
        values: &[Value],
    ) -> Result<Vec<Value>, Failure> {
        self.call(
            &Message::call(name, path, interface, member).with(values),
            ANSWER,
        )
    }

    /// Sends `call` and waits for its answer. What else comes meanwhile is kept for
    /// [`Bus::receive`].
    pub(crate) fn call(
        &mut self,
        call: &Message,
        patience: Duration,
    ) -> Result<Vec<Value>, Failure> {
        let until = Instant::now() + patience;
        let serial = self.send(call).map_err(Failure::Lost)?;
        loop {
            let Some(message) = self.next(Some(until)).map_err(Failure::Lost)? else {
                return Err(Failure::Lost(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "there was no answer in time",
                )));
            };
            match message.kind {
                Kind::Return if message.reply_to == Some(serial) => {
                    return message
                        .values()
                        .ok_or_else(|| Failure::Lost(io::ErrorKind::InvalidData.into()));
                }
                Kind::Error if message.reply_to == Some(serial) => {
                    let values = message.values().unwrap_or_default();
                    let words = values.first().and_then(Value::as_text).unwrap_or_default();
                    return Err(Failure::Refused {
                        words: words.to_owned(),
                        name: message.error,
                    });
                }
                Kind::Call | Kind::Signal if self.held.len() < MOST_HELD => {
                    self.held.push_back(message);
                }
                _ => {}
            }
        }
    }

    /// The next message, waited for as long as `patience` says, or without end. `None` when
    /// none came in time; an error when the connection is over.
    pub(crate) fn receive(&mut self, patience: Option<Duration>) -> io::Result<Option<Message>> {
        if let Some(message) = self.held.pop_front() {
            return Ok(Some(message));
        }
        self.next(patience.map(|patience| Instant::now() + patience))
    }

    fn next(&mut self, until: Option<Instant>) -> io::Result<Option<Message>> {
        loop {
            match Message::parse(&self.incoming) {
                Parsed::Whole(message, length) => {
                    self.incoming.drain(..length);
                    // A long one leaves its room behind for the next few, not for good.
                    self.incoming.shrink_to(64 << 10);
                    return Ok(Some(*message));
                }
                Parsed::Broken => return Err(io::ErrorKind::InvalidData.into()),
                Parsed::Partly => {}
            }
            let more = match until {
                Some(until) => wait_until(&self.stream, until)?,
                None => self.stream.set_read_timeout(None).map(|()| true)?,
            };
            if !more {
                return Ok(None);
            }
            let mut chunk = [0; 16 << 10];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    self.incoming
                        .extend_from_slice(chunk.get(..n).unwrap_or_default());
                    debug_assert!(self.incoming.len() <= message::LONGEST + chunk.len());
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Asks for a well-known name; true when it is ours.
    pub(crate) fn own(&mut self, name: &str, how: Ownership) -> bool {
        const LET_GO: u32 = 1;
        const TAKE: u32 = 2;
        const NO_WAITING: u32 = 4;
        let flags = NO_WAITING
            | match how {
                Ownership::Kept => TAKE,
                Ownership::UntilWanted => LET_GO,
            };
        let asked = [Value::text(name), Value::Uint32(flags)];
        // 1: it is ours now. 4: it was already.
        matches!(
            self.ask(DAEMON, "RequestName", &asked).as_deref(),
            Ok([Value::Uint32(1 | 4)])
        )
    }

    /// Gives a name up. Calls already on their way to us are still to be received.
    pub(crate) fn disown(&mut self, name: &str) {
        // Without the bus the name is gone too.
        let _ = self.ask(DAEMON, "ReleaseName", &[Value::text(name)]);
    }

    /// Whether anyone has the name `name`, without starting a service for it.
    pub(crate) fn has_owner(&mut self, name: &str) -> bool {
        self.ask(DAEMON, "NameHasOwner", &[Value::text(name)])
            .is_ok_and(|answer| answer == [Value::Bool(true)])
    }

    /// Asks to hear the signals that `rule` matches.
    pub(crate) fn listen(&mut self, rule: &str) -> Result<(), Failure> {
        self.ask(DAEMON, "AddMatch", &[Value::text(rule)])
            .map(|_| ())
    }

    /// Has the bus read its service files again: dbus-broker does only when asked.
    pub(crate) fn reload(&mut self) -> Result<(), Failure> {
        self.ask(DAEMON, "ReloadConfig", &[]).map(|_| ())
    }
}

/// A socket connected to one address.
fn socket_at(address: &str) -> io::Result<UnixStream> {
    let unusable = || io::Error::from(io::ErrorKind::Unsupported);
    let parts = address.trim().strip_prefix("unix:").ok_or_else(unusable)?;
    let part = |key: &str| {
        let value = parts
            .split(',')
            .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))?;
        Some(uri::unescape(value))
    };
    let place = match (part("path"), part("abstract")) {
        (Some(path), _) => SocketAddrUnix::new(path)?,
        (None, Some(name)) => SocketAddrUnix::new_abstract_name(&name)?,
        (None, None) => return Err(unusable()),
    };
    reach(&place, PATIENCE)
}
