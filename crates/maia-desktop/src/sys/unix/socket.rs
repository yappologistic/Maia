//! Unix sockets that never make a thread wait for good.

use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use rustix::io::{FdFlags, fcntl_setfd};
use rustix::net::sockopt::{Timeout, set_socket_timeout};
use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, connect, socket_with};

#[cfg(target_os = "linux")]
const OURS: SocketFlags = SocketFlags::CLOEXEC;
#[cfg(not(target_os = "linux"))]
const OURS: SocketFlags = SocketFlags::empty();

/// A stream to whoever listens at `place`. The kernel waits without end for a listener that
/// accepts nobody, so the wait is bounded before it begins.
pub(crate) fn reach(place: &SocketAddrUnix, patience: Duration) -> io::Result<UnixStream> {
    let socket = socket_with(AddressFamily::UNIX, SocketType::STREAM, OURS, None)?;
    // Programs that are started do not get it. macOS has no flag for that when it is made.
    fcntl_setfd(&socket, FdFlags::CLOEXEC)?;
    set_socket_timeout(&socket, Timeout::Send, Some(patience))?;
    connect(&socket, place)?;
    Ok(socket.into())
}

/// Lets the next read wait until `until` at most; false when that has passed.
pub(crate) fn wait_until(stream: &UnixStream, until: Instant) -> io::Result<bool> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Ok(false);
    }
    // The kernel rounds to its own ticks, and std takes zero for a mistake.
    match stream.set_read_timeout(Some(left.max(Duration::from_millis(1)))) {
        // macOS says so once both ends have said all they will: nothing is waited for then.
        Err(why) if why.kind() == io::ErrorKind::InvalidInput => Ok(true),
        set => set.map(|()| true),
    }
}

/// Everything until the other end stops writing: at most `most` bytes, and all of it before
/// `until`, however slowly it comes.
pub(crate) fn read_all(stream: &UnixStream, most: usize, until: Instant) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    let mut chunk = [0; 4 << 10];
    loop {
        if !wait_until(stream, until)? {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let got = match (&mut &*stream).read(&mut chunk) {
            Ok(0) => return Ok(all),
            Ok(n) => chunk.get(..n).unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if all.len() + got.len() > most {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        all.extend_from_slice(got);
    }
}
