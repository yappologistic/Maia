//! Unix sockets that never make a thread wait for good.

use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use rustix::net::sockopt::{Timeout, set_socket_timeout, socket_peercred};
use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, connect, socket_with};

/// A stream to whoever listens at `place`. The kernel waits without end for a listener that
/// accepts nobody, so the wait is bounded before it begins.
pub(crate) fn reach(place: &SocketAddrUnix, patience: Duration) -> io::Result<UnixStream> {
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )?;
    set_socket_timeout(&socket, Timeout::Send, Some(patience))?;
    connect(&socket, place)?;
    Ok(socket.into())
}

/// Whether the program at the other end runs as this user, as the kernel says.
pub(crate) fn is_ours(stream: &UnixStream) -> bool {
    socket_peercred(stream).is_ok_and(|peer| peer.uid == rustix::process::getuid())
}

/// Lets the next read wait until `until` at most; false when that has passed.
pub(crate) fn wait_until(stream: &UnixStream, until: Instant) -> io::Result<bool> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Ok(false);
    }
    // The kernel rounds to its own ticks, and std takes zero for a mistake.
    stream.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
    Ok(true)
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
