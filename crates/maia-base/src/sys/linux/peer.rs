//! Who is at the other end of a socket.

use std::os::unix::net::UnixStream;

use rustix::net::sockopt::socket_peercred;

/// Whether the program at the other end runs as this user, as the system says.
pub fn is_ours(stream: &UnixStream) -> bool {
    socket_peercred(stream).is_ok_and(|peer| peer.uid == rustix::process::getuid())
}
