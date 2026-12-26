//! Searching a file of any size without having it in memory.

use std::ops::ControlFlow;
use std::sync::{Arc, Mutex};

use maia_base::say;
use maia_base::text::Needle;
use maia_base::work::{self, Cancel, CancelOnDrop, lock};

use super::scan::{self, Piece};
use super::{Shared, View};
use crate::encoding::{Encoding, Written};

/// Matches that are remembered. There are more when the count says "+".
pub const MOST_MATCHES: usize = 100_000;

/// A search through a large file. It ends with this.
pub struct Search {
    query: String,
    length: usize,
    size: u64,
    current: usize,
    found: Arc<Mutex<Found>>,
    _cancel: CancelOnDrop,
}

#[derive(Debug, Default)]
struct Found {
    places: Vec<u64>,
    /// Bytes gone through.
    seen: u64,
    is_done: bool,
}

impl Search {
    pub(super) fn start(shared: &Arc<Shared>, query: &str) -> Option<Self> {
        let needle = match shared.view {
            View::Lines(encoding) => needle_in(encoding, query),
            View::Bytes => match bytes_of(query) {
                Some(bytes) => Needle::new(&bytes, true),
                None => Needle::typed(query),
            },
        };
        if query.is_empty() {
            return None;
        }
        let found = Arc::new(Mutex::new(Found::default()));
        let cancel = Cancel::new();
        let length = needle.as_ref().map_or(0, Needle::len);
        let is_running = needle.is_some_and(|needle| {
            let (shared, found, cancel) = (Arc::clone(shared), Arc::clone(&found), cancel.clone());
            let search = move || {
                match shared.view {
                    View::Lines(encoding) => lines(&shared, &needle, encoding, &found, &cancel),
                    View::Bytes => bytes(&shared, &needle, &found, &cancel),
                }
                lock(&found).is_done = true;
                shared.wake.wake();
            };
            work::start("file search", search).is_some()
        });
        lock(&found).is_done |= !is_running;
        Some(Self {
            query: query.to_owned(),
            length,
            size: shared.size,
            current: 0,
            found,
            _cancel: CancelOnDrop(cancel),
        })
    }

    /// What is searched for.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Bytes of the file that a match takes.
    pub fn length(&self) -> usize {
        self.length
    }

    /// Whether the whole file was searched, or as much as was needed for [`MOST_MATCHES`].
    pub fn is_done(&self) -> bool {
        lock(&self.found).is_done
    }

    /// The part of the file that was searched, from 0 to 1.
    pub fn progress(&self) -> f32 {
        (lock(&self.found).seen as f64 / self.size.max(1) as f64) as f32
    }

    /// Matches found so far. Of lines, those that have one.
    pub fn len(&self) -> usize {
        lock(&self.found).places.len()
    }

    /// Whether nothing was found so far.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The match that was gone to: its line, or its first byte where bytes are shown.
    pub fn current(&self) -> Option<u64> {
        lock(&self.found).places.get(self.current).copied()
    }

    /// The matches in a range of lines or bytes, for marking them.
    pub fn within(&self, range: std::ops::Range<u64>) -> Vec<u64> {
        let found = lock(&self.found);
        let start = found.places.partition_point(|&place| place < range.start);
        let rest = found.places.iter().skip(start).copied();
        rest.take_while(|&place| place < range.end).collect()
    }

    /// Goes to the next match or the one before, round the ends.
    pub fn step(&mut self, forward: bool) {
        let count = self.len();
        if count > 0 {
            self.current = (self.current + if forward { 1 } else { count - 1 }) % count;
        }
    }

    /// "3 of 12", or how far the search is. With a "+" there are more than were remembered.
    pub fn count(&self) -> String {
        let found = lock(&self.found);
        let count = say::number(found.places.len() as u64);
        let more = match found.places.len() {
            _ if !found.is_done => "…",
            MOST_MATCHES.. => "+",
            _ => "",
        };
        match found.places.len() {
            0 if found.is_done => "No matches".to_owned(),
            0 => format!("Searching… {}%", found.seen * 100 / self.size.max(1)),
            _ => format!("{} of {count}{more}", self.current + 1),
        }
    }
}

/// What to look for in a text of this encoding. `None` when it cannot be in there.
fn needle_in(encoding: Encoding, query: &str) -> Option<Needle> {
    let written = Written {
        encoding,
        has_mark: false,
    };
    let is_exact = query.chars().any(char::is_uppercase);
    Needle::new(&written.write(query).ok()?, is_exact)
}

/// The bytes that pairs of digits stand for: `de ad`, or `0xdead`. Without a sign that they are
/// meant, `cafe` is a word.
fn bytes_of(query: &str) -> Option<Vec<u8>> {
    let query = query.trim();
    let bare = query.strip_prefix("0x");
    if bare.is_none() && !query.contains(' ') {
        return None;
    }
    let digits: Vec<u8> = bare
        .unwrap_or(query)
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .map(|byte| (byte as char).to_digit(16).map(|digit| digit as u8))
        .collect::<Option<_>>()?;
    let (pairs, odd) = digits.as_chunks::<2>();
    let is_whole = odd.is_empty() && !pairs.is_empty();
    is_whole.then(|| pairs.iter().map(|[high, low]| high << 4 | low).collect())
}

/// Finds the lines with a match.
fn lines(
    shared: &Shared,
    needle: &Needle,
    encoding: Encoding,
    found: &Mutex<Found>,
    cancel: &Cancel,
) {
    let unit = encoding.unit();
    let count = |bytes: &[u8]| match unit {
        1 => memchr::memchr_iter(b'\n', bytes).count() as u64,
        _ => encoding.line_ends(bytes).count() as u64,
    };
    // Lines with a match, counted from the first in the piece, and the breaks in it.
    let look = |piece: Piece<'_>| {
        let mut places = Vec::new();
        let (mut at, mut line) = (0, 0);
        while let Some(rest) = piece.bytes.get(at..)
            && let Some(next) = needle.find(rest).map(|next| at + next)
            && next < piece.own
        {
            if !next.is_multiple_of(unit) {
                // The second half of one character and the first of another.
                line += count(piece.bytes.get(at..=next).unwrap_or_default());
                at = next + 1;
                continue;
            }
            line += count(piece.bytes.get(at..next).unwrap_or_default());
            places.push(line);
            // One match in a line is enough to go to it.
            let own = piece.bytes.get(next..piece.own).unwrap_or_default();
            let Some(end) = encoding.line_ends(own).next() else {
                return (places, line);
            };
            at = next + end;
            line += 1;
        }
        line += count(piece.bytes.get(at..piece.own).unwrap_or_default());
        (places, line)
    };
    let mut before = 0;
    let take = |(places, breaks): (Vec<u64>, u64), seen| {
        let first = before;
        before += breaks;
        keep(
            shared,
            found,
            seen,
            places.into_iter().map(|line| first + line),
        )
    };
    let beyond = needle.len() - 1;
    scan::run(
        &shared.file,
        shared.size,
        (unit as u64, beyond),
        cancel,
        look,
        take,
    );
}

/// Finds every match by its first byte.
fn bytes(shared: &Shared, needle: &Needle, found: &Mutex<Found>, cancel: &Cancel) {
    let look = |piece: Piece<'_>| {
        let places = needle.find_all(piece.bytes);
        places
            .take_while(|&at| at < piece.own)
            .take(MOST_MATCHES)
            .collect::<Vec<_>>()
    };
    let mut start = 0;
    let take = |places: Vec<usize>, seen| {
        let first = std::mem::replace(&mut start, seen);
        keep(
            shared,
            found,
            seen,
            places.into_iter().map(|at| first + at as u64),
        )
    };
    let beyond = needle.len() - 1;
    scan::run(&shared.file, shared.size, (1, beyond), cancel, look, take);
}

fn keep(
    shared: &Shared,
    found: &Mutex<Found>,
    seen: u64,
    places: impl Iterator<Item = u64>,
) -> ControlFlow<()> {
    let mut found = lock(found);
    let last = found.places.last().copied();
    // A line that goes over from one piece to the next may have matches in both.
    let places = places.skip_while(|&place| Some(place) == last);
    let room = MOST_MATCHES - found.places.len();
    found.places.extend(places.take(room));
    found.seen = seen;
    let is_full = found.places.len() >= MOST_MATCHES;
    drop(found);
    shared.wake.wake();
    if is_full {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_of_digits_are_bytes() {
        assert_eq!(bytes_of("de ad be ef"), Some(vec![0xde, 0xad, 0xbe, 0xef]));
        assert_eq!(bytes_of(" 0xDEad "), Some(vec![0xde, 0xad]));
        for text in ["cafe", "de a", "0x", "0xg0", "two words", "é é", " "] {
            assert_eq!(bytes_of(text), None, "{text}");
        }
    }
}
