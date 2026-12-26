//! Numbers that nobody can guess.

use std::io;

use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

/// Fills `bytes` with them.
pub fn fill(bytes: &mut [u8]) -> io::Result<()> {
    // SAFETY: the slice carries its own length, and no algorithm is named, as this flag wants it.
    let answer = unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    answer.ok().map_err(|error| super::wide::error(&error))
}
