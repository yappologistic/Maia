//! Who is at the other end of a socket.

use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

/// Whether the program at the other end runs as this user, as the system says.
pub fn is_ours(stream: &UnixStream) -> bool {
    let (mut user, mut group) = (0, 0);
    // SAFETY: the socket is open for as long as it is borrowed, and both numbers go into live
    // locals.
    let answer = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut user, &raw mut group) };
    // SAFETY: it takes nothing and cannot fail.
    answer == 0 && user == unsafe { libc::getuid() }
}
