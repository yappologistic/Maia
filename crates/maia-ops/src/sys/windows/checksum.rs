//! Checksums by the system itself, which has no program that every computer has and that reads what
//! it is given.

use std::fmt::Write;
use std::fs::File;
use std::io::{self, Read};

use maia_base::own::digest::{Digest, Way};
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::checksum::Kind;

/// How much is read at a time.
const BLOCK: usize = 1 << 20;

/// The digits for what is in `file`.
pub(crate) fn digits(mut file: File, kind: Kind, _: &Tools, cancel: &Cancel) -> io::Result<String> {
    let mut digest = Digest::new(match kind {
        Kind::Md5 => Way::Md5,
        Kind::Sha1 => Way::Sha1,
        Kind::Sha256 => Way::Sha256,
        Kind::Sha512 => Way::Sha512,
    })?;
    let mut block = vec![0; BLOCK];
    while !cancel.is_cancelled() {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        digest.add(block.get(..read).unwrap_or_default())?;
    }
    let mut digits = String::new();
    for byte in digest.end()? {
        let _ = write!(digits, "{byte:02x}");
    }
    Ok(digits)
}
