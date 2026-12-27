//! Numbers that nobody can guess.

use std::io;

/// Fills `bytes` with them.
pub fn fill(bytes: &mut [u8]) -> io::Result<()> {
    // It gives no more than 256 at once.
    for part in bytes.chunks_mut(256) {
        // SAFETY: the pointer and the length are those of a slice that may be written.
        if unsafe { libc::getentropy(part.as_mut_ptr().cast(), part.len()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
