//! Bytes on their way into a file, however many a small archive says there are.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::time::SystemTime;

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

/// Undoes a .gz of one part or more, with the check at the end of each. What follows that is
/// nothing, as it is to all programs.
///
/// The decoder says so in place of the last bytes it undid, when it meets both in what it was given
/// at once. So the file is begun anew then, and is given byte by byte near where that was.
pub(super) struct Gunzip<'a> {
    file: File,
    state: &'a State,
    decoder: Decoder<Pieces<'a>>,
    /// How much came out of it.
    given: u64,
    pass: Pass,
    /// How large the file was when it was begun, and when it was changed.
    was: (u64, Option<SystemTime>),
}

/// How a .gz is gone over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    First,
    /// With care for what comes after its end.
    Second,
    /// It was not gone over again to where it was, so nothing of it is right any more.
    Broken,
}

impl<'a> Gunzip<'a> {
    pub(super) fn new(file: File, state: &'a State) -> io::Result<Self> {
        let pieces = Pieces {
            file: file.try_clone()?,
            counts: Some(state),
            large: u64::MAX,
        };
        Ok(Self {
            was: size_and_time(&file)?,
            file,
            state,
            decoder: Decoder::new(pieces, Format::Gzip),
            given: 0,
            pass: Pass::First,
        })
    }

    /// Goes to where it was, with care for what comes after that.
    fn again(&mut self) -> io::Result<()> {
        self.pass = Pass::Broken;
        if size_and_time(&self.file)? != self.was {
            return Err(damaged());
        }
        // The one that the decoder reads is at the same place.
        let met = self.file.stream_position()?;
        self.file.rewind()?;
        let pieces = Pieces {
            file: self.file.try_clone()?,
            counts: None,
            large: met.saturating_sub(PIECE as u64),
        };
        self.decoder = Decoder::new(pieces, Format::Gzip);
        let mut before = (&mut self.decoder).take(self.given);
        let mut nowhere = io::sink();
        if pour(self.state, &mut before, &mut nowhere, |_| Ok(()))? < self.given {
            return Err(damaged());
        }
        self.pass = Pass::Second;
        Ok(())
    }
}

impl Read for Gunzip<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.pass == Pass::Broken {
                return Err(damaged());
            }
            match self.decoder.read(into) {
                Ok(read) => {
                    self.given += read as u64;
                    return Ok(read);
                }
                Err(error) if !is_followed(&error) => return Err(error),
                Err(_) if self.pass == Pass::Second => return Ok(0),
                // Not as one that was interrupted: whoever reads would only go on then. That the
                // job is cancelled is told by `stopped`.
                Err(_) => self.again().map_err(|error| match error.kind() {
                    io::ErrorKind::Interrupted => damaged(),
                    _ => error,
                })?,
            }
        }
    }
}

fn size_and_time(file: &File) -> io::Result<(u64, Option<SystemTime>)> {
    let about = file.metadata()?;
    Ok((about.len(), about.modified().ok()))
}

/// Whether a .gz is over and something else comes after it.
fn is_followed(error: &io::Error) -> bool {
    let what = error.get_ref().and_then(|it| it.downcast_ref());
    matches!(what, Some(DeflateError::TrailingData))
}

/// The most a decoder is given at once.
const PIECE: usize = 8 << 10;

/// A file for a decoder.
struct Pieces<'a> {
    file: File,
    /// The job for which it counts as done.
    counts: Option<&'a State>,
    /// So many bytes come in large pieces, and what follows one by one.
    large: u64,
}

impl Read for Pieces<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let most = self.large.clamp(1, PIECE as u64);
        let read = (&mut self.file).take(most).read(into)?;
        self.large = self.large.saturating_sub(read as u64);
        if let Some(state) = self.counts {
            count(state, read as u64);
        }
        Ok(read)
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

/// `error` of a job, or that it was cancelled if it was: what is read fails with that too.
pub(super) fn stopped(state: &State, error: io::Error) -> io::Error {
    if state.cancelled() {
        io::ErrorKind::Interrupted.into()
    } else {
        told(error)
    }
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

    /// Whoever reads tries again when it was only interrupted, and would get bytes from the wrong
    /// place.
    #[test]
    fn what_is_cancelled_while_a_file_is_gone_over_again_gives_no_wrong_bytes() {
        let f = crate::fixture::Fixture::new("cancelled-again");
        let bytes: Vec<u8> = (0..100_000_u32)
            .map(|at| (at.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let mut pressed = rune_deflate::compress_gzip(&bytes, 6);
        pressed.extend([0; 512]);
        let path = f.path("x.gz");
        std::fs::write(&path, &pressed).unwrap();
        let half = bytes.len() / 2;
        for way in ["goes on", "is cancelled", "is another by now"] {
            let cancel = Cancel::new();
            let state = State::cancelled_by(Wake::none(), &cancel);
            let mut from = Gunzip::new(File::open(&path).unwrap(), &state).unwrap();
            let (mut first, mut rest) = (vec![0; half], vec![0; half]);
            from.read_exact(&mut first).unwrap();
            match way {
                "is cancelled" => cancel.cancel(),
                "is another by now" => {
                    std::fs::write(&path, &pressed[..pressed.len() - 1]).unwrap();
                }
                _ => {}
            }
            let done = from.read_exact(&mut rest);
            if way == "goes on" {
                done.unwrap();
                assert!(first == bytes[..half] && rest == bytes[half..]);
                assert_eq!(from.read(&mut rest).unwrap(), 0);
            } else {
                assert!(done.is_err() && from.read(&mut rest).is_err(), "it {way}");
            }
        }
    }
}
