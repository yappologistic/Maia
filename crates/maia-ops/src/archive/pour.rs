//! Bytes on their way into a file, however many a small archive says there are.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use maia_base::mounts::space;
use rune_deflate::{Decoder, DeflateError, Encoder, Format};

use crate::job::state::State;

/// How much is on its way at once.
pub(super) const CHUNK: usize = 256 << 10;

/// How much may still be unpacked. A few bytes can say that they are more than any disk holds.
#[derive(Debug)]
pub(super) struct Room(u64);

impl Room {
    /// What is free where `folder` is, less a little that everything else there goes on with.
    pub(super) fn beside(folder: &Path) -> Self {
        // Some disks that are far away say that they have nothing at all.
        let known = space(folder).filter(|(all, _)| *all != 0);
        Self(known.map_or(u64::MAX, |(_, free)| free - free / 20))
    }

    #[cfg(test)]
    pub(super) fn of(bytes: u64) -> Self {
        Self(bytes)
    }

    pub(super) fn take(&mut self, bytes: u64) -> io::Result<()> {
        let left = self.0.checked_sub(bytes);
        self.0 = left.ok_or(io::ErrorKind::StorageFull)?;
        Ok(())
    }
}

/// Pours all of `from` into `to`, or until the job is cancelled. `each` is told of what comes
/// before it is written, and can refuse it.
pub(super) fn pour(
    state: &State,
    from: &mut impl Read,
    to: &mut impl Write,
    mut each: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<u64> {
    let mut chunk = vec![0; CHUNK];
    let mut poured = 0;
    loop {
        state.check()?;
        let read = from.read(&mut chunk)?;
        if read == 0 {
            return Ok(poured);
        }
        each(read as u64)?;
        to.write_all(chunk.get(..read).unwrap_or_default())?;
        poured += read as u64;
    }
}

/// A file whose bytes count as done for a job once they are read.
pub(super) struct Counted<'a> {
    pub(super) file: File,
    pub(super) state: &'a State,
}

impl Read for Counted<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(into)?;
        count(self.state, read as u64);
        Ok(read)
    }
}

/// Undoes a .gz, with its check at the end. What follows that is nothing, as it is to all programs.
pub(super) struct Gunzip<R>(Decoder<R>);

impl<R: Read> Gunzip<R> {
    pub(super) fn new(from: R) -> Self {
        Self(Decoder::new(from, Format::Gzip))
    }
}

impl<R: Read> Read for Gunzip<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into).or_else(|error| {
            let what = error.get_ref().and_then(|it| it.downcast_ref());
            match what {
                Some(DeflateError::TrailingData) => Ok(0),
                _ => Err(error),
            }
        })
    }
}

/// So many more bytes are done.
pub(super) fn count(state: &State, bytes: u64) {
    state.bytes.set_done(state.bytes.get().done + bytes);
    state.tick();
}

/// Presses what is written to it. The encoder keeps everything until it is told not to, so it is
/// told that after every so many bytes.
pub(super) struct Press<W: Write> {
    encoder: Encoder<W>,
    held: usize,
}

impl<W: Write> Press<W> {
    /// Which cost a ten thousandth of what it could save.
    const MOST: usize = 1 << 20;

    pub(super) fn new(to: W, format: Format, level: u8) -> Self {
        Self {
            encoder: Encoder::new(to, format, level),
            held: 0,
        }
    }

    pub(super) fn finish(self) -> io::Result<W> {
        self.encoder.finish()
    }
}

impl<W: Write> Write for Press<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.encoder.write(bytes)?;
        self.held += written;
        if self.held >= Self::MOST {
            self.flush()?;
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.held = 0;
        self.encoder.flush()
    }
}

/// What an archive is said to be that cannot be read to its end.
pub(super) fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "It is damaged or cut off")
}

/// `error` for a person, when it says no more than that something is wrong with the bytes.
pub(super) fn told(error: io::Error) -> io::Error {
    match error.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => damaged(),
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use maia_base::Wake;
    use maia_base::work::Cancel;

    use super::*;

    #[test]
    fn no_more_is_written_than_there_is_room_for() {
        let state = State::cancelled_by(Wake::none(), &Cancel::new());
        let bytes = vec![7; CHUNK * 2 + 5];
        let run = |room: u64| {
            let (mut room, mut out) = (Room::of(room), Vec::new());
            let done = pour(&state, &mut &bytes[..], &mut out, |more| room.take(more));
            (done.map_err(|error| error.kind()), out.len())
        };
        let all = bytes.len() as u64;
        assert_eq!(run(all), (Ok(all), bytes.len()));
        assert_eq!(run(all - 1), (Err(io::ErrorKind::StorageFull), CHUNK * 2));
        let here = Room::beside(&std::env::temp_dir()).0;
        assert!(here > 0 && here < u64::MAX);
    }
}
