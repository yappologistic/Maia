//! Reads what a program prints up to a size, and ends it there.

use std::io;
use std::time::{Duration, Instant};

use maia_base::tool::Tool;
use maia_base::work::Cancel;

use super::stream::{Heard, Stream};

/// The first `most` bytes that `tool` prints, and whether there was more.
pub(crate) fn beginning(tool: Tool, most: usize, cancel: &Cancel) -> io::Result<(Vec<u8>, bool)> {
    const PATIENCE: Duration = Duration::from_secs(60);
    let mut git = Stream::start(tool)?;
    let begun = Instant::now();
    let mut read = Vec::new();
    while git.read(&mut read)? != Heard::End {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if begun.elapsed() > PATIENCE {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "git took too long"));
        }
        if read.len() > most {
            read.truncate(most);
            return Ok((read, true));
        }
    }
    git.end()?;
    Ok((read, false))
}
