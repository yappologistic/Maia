//! Where the one Maia of a session listens: a socket of this person alone, and a lock beside it
//! that the listening one holds for as long as it runs.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::fs::{FlockOperation, flock};
use rustix::net::SocketAddrUnix;

use maia_base::own::peer::is_ours;

use super::socket::{reach, read_all};
use crate::place::{Folders, Session};
use crate::single::{LONGEST, PATIENCE};

/// The socket of this session.
pub(crate) fn place(folders: &Folders, session: &Session) -> PathBuf {
    let user = rustix::process::getuid().as_raw();
    let display = session.display_name.replace('/', "_");
    // Without a runtime folder, one of the person's own: /tmp is everybody's.
    let folder = match &folders.runtime {
        Some(runtime) => runtime.clone(),
        None => folders.state.join("maia"),
    };
    folder.join(format!("maia-{user}-{display}.sock"))
}

/// Says `message` to who listens at `socket`; whether it was taken.
pub(crate) fn say(socket: &Path, message: &[u8]) -> io::Result<bool> {
    let stream = reach(&SocketAddrUnix::new(socket)?, PATIENCE)?;
    // Another user's program at that place gets nothing.
    if !is_ours(&stream) {
        return Ok(false);
    }
    (&stream).write_all(message)?;
    stream.shutdown(Shutdown::Write)?;
    Ok(read_all(&stream, 16, Instant::now() + PATIENCE)? == b"ok")
}

/// The right to be the one Maia of this session. It ends when this is dropped.
#[derive(Debug)]
pub(crate) struct Listener {
    listener: UnixListener,
    _lock: File,
}

/// Becomes the one that listens at `socket`; `None` while another does. The lock goes with
/// the process that holds it, so a socket found while holding it was left by a crash.
pub(crate) fn claim(socket: &Path) -> io::Result<Option<Listener>> {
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
    /// Has `take` answer each message that comes, for as long as the program runs.
    pub(crate) fn answer(&self, mut take: impl FnMut(&[u8]) -> bool) {
        loop {
            match self.listener.accept() {
                // A client that did not finish its request is no reason to stop.
                Ok((stream, _)) => drop(one(&stream, &mut take)),
                // Out of descriptors, most likely: not a loop to spin in.
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }
}

fn one(stream: &UnixStream, take: &mut impl FnMut(&[u8]) -> bool) -> io::Result<()> {
    if !is_ours(stream) {
        return Ok(());
    }
    stream.set_write_timeout(Some(PATIENCE))?;
    let message = read_all(stream, LONGEST, Instant::now() + PATIENCE)?;
    let taken = take(&message);
    (&*stream).write_all(if taken { b"ok" } else { b"no" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, until};

    #[test]
    fn only_this_person_gets_in_and_one_that_says_nothing_keeps_nobody_out() {
        let socket = folder("door").join("deep/maia.sock");
        let listener = claim(&socket).unwrap().unwrap();
        let mode = fs::metadata(&socket).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        maia_base::work::start("door", move || listener.answer(|message| message == b"yes"));
        let silent = UnixStream::connect(&socket).unwrap();
        (&silent).write_all(b"y").unwrap();
        drop(silent);
        assert!(say(&socket, b"yes").unwrap());
        assert!(!say(&socket, b"no").unwrap());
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
    fn without_a_runtime_folder_the_socket_is_in_the_home() {
        let mut folders = Folders::below(Path::new("/f"));
        let mut session = Session::bare();
        let with = place(&folders, &session);
        assert!(with.starts_with("/f/run") && with.to_string_lossy().ends_with("-wayland-0.sock"));
        session.display_name = ":1".into();
        assert_ne!(place(&folders, &session), with);
        folders.runtime = None;
        assert!(place(&folders, &session).starts_with("/f/home/.local/state/maia"));
    }
}
