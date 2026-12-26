//! Knowing a file by how it starts, from the database's `magic` table.
//!
//! A section is `[priority:type]` and rules, one after another:
//! `[indent]>offset=` then two bytes of length, the value, and optionally `&` with a mask as
//! long as the value, `~` with a word size, `+` with how far on the value may begin.

/// The most rules kept; the real table has some 1500.
const MOST_RULES: usize = 20_000;
/// How deep rules hang below another. The real table goes to 4.
const DEEPEST: usize = 16;

#[derive(Debug)]
struct Test {
    offset: usize,
    value: Vec<u8>,
    mask: Vec<u8>,
    range: usize,
    /// Of those that need this one too, one has to hold; without any, this is enough.
    then: Vec<Self>,
}

/// The table.
#[derive(Debug, Default)]
pub(super) struct Magic {
    /// Priority, type and its tests, the most important first.
    kinds: Vec<(u32, String, Vec<Test>)>,
    rules: usize,
}

impl Magic {
    /// Takes in one table. What is there already counts for more at the same priority.
    pub(super) fn add(&mut self, table: &[u8]) {
        if let Some(mut rest) = table.strip_prefix(b"MIME-Magic\0\n") {
            while let Some(after) = self.section(rest) {
                rest = after;
            }
        }
        self.kinds
            .sort_by_key(|(priority, _, _)| std::cmp::Reverse(*priority));
    }

    /// Takes in types by the bytes that their files start with.
    pub(super) fn add_starts(&mut self, starts: &[(&str, &[u8])]) {
        for (mime, start) in starts {
            let test = Test {
                offset: 0,
                value: start.to_vec(),
                mask: Vec::new(),
                range: 1,
                then: Vec::new(),
            };
            self.kinds.push((50, (*mime).to_owned(), vec![test]));
        }
    }

    fn section<'a>(&mut self, table: &'a [u8]) -> Option<&'a [u8]> {
        let end = table.iter().position(|&byte| byte == b'\n')?;
        let head = std::str::from_utf8(table.get(..end)?).ok()?;
        let (priority, mime) = head.strip_prefix('[')?.strip_suffix(']')?.split_once(':')?;
        let mut rest = table.get(end + 1..)?;
        let mut tests = Vec::new();
        while rest.first().is_some_and(|&byte| byte != b'[') {
            let (depth, test, after) = rule(rest)?;
            rest = after;
            self.rules += 1;
            if self.rules > MOST_RULES {
                return None;
            }
            if let Some(level) = level(&mut tests, depth) {
                level.push(test);
            }
        }
        self.kinds
            .push((priority.parse().ok()?, mime.to_owned(), tests));
        Some(rest)
    }

    /// The type of a file that starts with `start`.
    pub(super) fn of(&self, start: &[u8]) -> Option<&str> {
        let kind = self
            .kinds
            .iter()
            .find(|(_, _, tests)| tests.iter().any(|test| test.holds(start)));
        kind.map(|(_, mime, _)| mime.as_str())
    }
}

/// Where a rule at `depth` goes: below the last one of each level above.
fn level(tests: &mut Vec<Test>, depth: usize) -> Option<&mut Vec<Test>> {
    match depth {
        0 => Some(tests),
        _ => level(&mut tests.last_mut()?.then, depth - 1),
    }
}

/// One rule with its depth, and what is after it.
fn rule(line: &[u8]) -> Option<(usize, Test, &[u8])> {
    let (depth, rest) = number(line);
    let (offset, rest) = number(rest.strip_prefix(b">")?);
    let rest = rest.strip_prefix(b"=")?;
    let (length, rest) = rest.split_first_chunk::<2>()?;
    let length = usize::from(u16::from_be_bytes(*length));
    let (value, mut rest) = rest.split_at_checked(length)?;
    let mut test = Test {
        offset: offset?,
        value: value.to_vec(),
        mask: Vec::new(),
        range: 1,
        then: Vec::new(),
    };
    if let Some(after) = rest.strip_prefix(b"&") {
        let (mask, after) = after.split_at_checked(length)?;
        test.mask = mask.to_vec();
        rest = after;
    }
    if let Some(after) = rest.strip_prefix(b"~") {
        let (word, after) = number(after);
        rest = after;
        // The table is big-endian; a file from this computer has its numbers the other way.
        if cfg!(target_endian = "little")
            && let Some(word @ (2 | 4)) = word
        {
            for part in [&mut test.value, &mut test.mask] {
                for number in part.chunks_exact_mut(word) {
                    number.reverse();
                }
            }
        }
    }
    if let Some(after) = rest.strip_prefix(b"+") {
        let (range, after) = number(after);
        test.range = range?;
        rest = after;
    }
    // Later versions may add fields; the line ends all the same.
    let end = rest.iter().position(|&byte| byte == b'\n')?;
    let depth = depth.unwrap_or(0);
    (depth <= DEEPEST).then_some((depth, test, rest.get(end + 1..)?))
}

/// The number at the start of `bytes`, and what is after it.
fn number(bytes: &[u8]) -> (Option<usize>, &[u8]) {
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let (number, rest) = bytes.split_at_checked(digits).unwrap_or((&[], bytes));
    let number = std::str::from_utf8(number).ok();
    (number.and_then(|number| number.parse().ok()), rest)
}

impl Test {
    fn holds(&self, start: &[u8]) -> bool {
        let Some(start_here) = start.get(self.offset..) else {
            return false;
        };
        let mut places = start_here.windows(self.value.len().max(1)).take(self.range);
        places.any(|place| self.is(place))
            && (self.then.is_empty() || self.then.iter().any(|test| test.holds(start)))
    }

    fn is(&self, place: &[u8]) -> bool {
        if self.mask.is_empty() {
            return place == self.value;
        }
        let pairs = place.iter().zip(&self.value).zip(&self.mask);
        self.value.len() == place.len()
            && pairs
                .into_iter()
                .all(|((here, value), mask)| here & mask == value & mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_nest_mask_and_range() {
        let table = b"MIME-Magic\0\n\
            [50:a/low]\n>0=\0\x01X\n\
            [80:a/nested]\n>0=\0\x01X\n1>2=\0\x01Y\n1>3=\0\x01Z\n\
            [70:a/masked]\n>0=\0\x02\x10\x20&\xf0\xf0\n\
            [60:a/ranged]\n>1=\0\x03abc+5\n\
            [60:a/word]\n>8=\0\x02\x01\x02~2\n";
        let mut magic = Magic::default();
        magic.add(table);
        assert_eq!(magic.of(b"X"), Some("a/low"));
        assert_eq!(magic.of(b"X.Y"), Some("a/nested"));
        assert_eq!(magic.of(b"X..Z"), Some("a/nested"));
        assert_eq!(magic.of(b"\x1f\x2a"), Some("a/masked"));
        assert_eq!(magic.of(b"-----abc"), Some("a/ranged"));
        assert_eq!(magic.of(b"------abc"), None);
        let word = 0x0102_u16.to_ne_bytes();
        assert_eq!(
            magic.of(&[&[0; 8], word.as_slice()].concat()),
            Some("a/word")
        );
        assert_eq!(magic.of(b""), None);
    }

    #[test]
    fn a_damaged_table_is_read_as_far_as_it_goes() {
        let whole =
            b"MIME-Magic\0\n[50:a/b]\n>0=\0\x01X\n1>0=\0\x04abcd&1234\n[40:c/d]\n>0=\0\x01Y\n";
        for end in 0..whole.len() {
            let mut magic = Magic::default();
            magic.add(whole.get(..end).unwrap());
            let _ = magic.of(b"XYZ");
        }
        for bad in [
            &b"MIME-Magic\0\n[50:a/b]\n99999999999999999999999>0=\0\x01X\n"[..],
            b"MIME-Magic\0\n[50:a/b]\n>0=\xff\xffX\n",
            b"MIME-Magic\0\n[50:a/b]\n>0=\0\0\n",
        ] {
            let mut magic = Magic::default();
            magic.add(bad);
            assert_eq!(magic.of(b"abc"), None);
        }
    }
}
