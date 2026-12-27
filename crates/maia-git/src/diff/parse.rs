//! Reads what git's diff commands print.

use std::ops::Range;

use super::{Diff, Hunk, Line, LineKind, Nothing};

impl Diff {
    /// Reads the patch of one file. `applies` is whether its hunks may become patches: those of
    /// a renamed file would carry the renaming with them.
    pub(crate) fn parse(raw: Vec<u8>, is_cut: bool, applies: bool) -> Self {
        let mut reading = Reading {
            raw: &raw,
            at: 0,
            lines: Vec::new(),
            hunks: Vec::new(),
            binary: false,
        };
        reading.read(applies);
        let Reading {
            lines,
            mut hunks,
            binary,
            ..
        } = reading;
        if let Some(last) = hunks.last_mut().filter(|_| is_cut) {
            // It may lack its end.
            last.header = 0..0;
        }
        let nothing = match (hunks.is_empty(), binary) {
            (false, _) => None,
            (true, true) => Some(Nothing::Binary),
            (true, false) => Some(Nothing::NoTextChanged),
        };
        let mut diff = Self {
            raw,
            lines,
            hunks,
            is_cut,
            nothing,
        };
        diff.pair();
        diff
    }

    /// A whole new file, or its beginning.
    pub(crate) fn of_new_file(contents: &[u8], is_cut: bool) -> Self {
        if contents.is_empty() {
            return Self::without_lines(Nothing::Empty);
        }
        if !super::is_text(contents) {
            return Self::without_lines(Nothing::Binary);
        }
        let mut diff = Self {
            raw: contents.to_vec(),
            is_cut,
            ..Self::default()
        };
        let mut at = 0;
        while let Some(rest) = contents.get(at..).filter(|rest| !rest.is_empty()) {
            let end = memchr::memchr(b'\n', rest);
            let to = at + end.unwrap_or(rest.len());
            diff.lines.push(Line {
                kind: LineKind::Added,
                old: 0,
                new: diff.lines.len() as u32 + 1,
                from: at as u32,
                to: to as u32,
                mate: None,
                unended: end.is_none(),
            });
            at = to + 1;
        }
        diff.hunks.push(Hunk {
            lines: 0..diff.lines.len(),
            old_start: 0,
            new_start: 1,
            heading: String::new(),
            header: 0..0,
        });
        diff
    }

    /// Puts each removed line beside the added one that took its place.
    fn pair(&mut self) {
        for hunk in &self.hunks {
            let mut at = hunk.lines.start;
            while at < hunk.lines.end {
                let run = |from: usize, kind| {
                    let rest = self.lines.get(from..hunk.lines.end).unwrap_or_default();
                    from + rest.iter().take_while(|line| line.kind == kind).count()
                };
                let added_from = run(at, LineKind::Removed);
                let added_to = run(added_from, LineKind::Added);
                for (removed, added) in (at..added_from).zip(added_from..added_to) {
                    if let Some(line) = self.lines.get_mut(removed) {
                        line.mate = Some(added as u32);
                    }
                    if let Some(line) = self.lines.get_mut(added) {
                        line.mate = Some(removed as u32);
                    }
                }
                at = added_to.max(at + 1);
            }
        }
    }
}

struct Reading<'a> {
    raw: &'a [u8],
    at: usize,
    lines: Vec<Line>,
    hunks: Vec<Hunk>,
    binary: bool,
}

/// `@@ -12,5 +12,7 @@ fn main() {`
struct Heading {
    old: Range<u32>,
    new: Range<u32>,
    rest: String,
}

impl Heading {
    fn parse(line: &[u8]) -> Option<Self> {
        let line = String::from_utf8_lossy(line.strip_prefix(b"@@ -")?);
        let (old, rest) = line.split_once(" +")?;
        let (new, rest) = rest.split_once(" @@")?;
        let range = |told: &str| {
            let (start, count) = told.split_once(',').unwrap_or((told, "1"));
            let start: u32 = start.parse().ok()?;
            Some(start..start.checked_add(count.parse().ok()?)?)
        };
        Some(Self {
            old: range(old)?,
            new: range(new)?,
            rest: super::shown(rest.trim().as_bytes()).into_owned(),
        })
    }
}

impl<'a> Reading<'a> {
    /// The next line without its break, and where it is.
    fn next_line(&mut self) -> Option<(&'a [u8], Range<u32>)> {
        let rest = self.raw.get(self.at..).filter(|rest| !rest.is_empty())?;
        let end = memchr::memchr(b'\n', rest).unwrap_or(rest.len());
        let from = self.at;
        self.at += end + 1;
        Some((rest.get(..end)?, from as u32..(from + end) as u32))
    }

    fn read(&mut self, applies: bool) {
        let mut header = 0..0;
        while let Some((line, place)) = self.next_line() {
            if let Some(heading) = Heading::parse(line) {
                let header = if applies { header.clone() } else { 0..0 };
                self.read_hunk(heading, header);
                continue;
            }
            if line.starts_with(b"diff ") {
                header = place.start..place.start;
            }
            self.binary |= line.starts_with(b"Binary files ") || line == b"GIT binary patch";
            header.end = place.end + 1;
        }
    }

    /// Reads as many lines as the heading promises, so that none of the contents is ever taken
    /// for a heading.
    fn read_hunk(&mut self, heading: Heading, header: Range<u32>) {
        let first = self.lines.len();
        let (mut old, mut new) = (heading.old.clone(), heading.new.clone());
        while !old.is_empty() || !new.is_empty() {
            let Some((line, place)) = self.next_line() else {
                break;
            };
            // Some tools leave the space off an empty line.
            let kind = match line.first() {
                Some(b' ') | None if !old.is_empty() && !new.is_empty() => LineKind::Same,
                Some(b'-') if !old.is_empty() => LineKind::Removed,
                Some(b'+') if !new.is_empty() => LineKind::Added,
                Some(b'\\') => {
                    self.end_without_break();
                    continue;
                }
                _ => break,
            };
            let number = |side: &mut Range<u32>, there| {
                if there { side.next().unwrap_or(0) } else { 0 }
            };
            self.lines.push(Line {
                kind,
                old: number(&mut old, kind != LineKind::Added),
                new: number(&mut new, kind != LineKind::Removed),
                from: (place.start + 1).min(place.end),
                to: place.end,
                mate: None,
                unended: false,
            });
        }
        if self.raw.get(self.at) == Some(&b'\\') {
            self.next_line();
            self.end_without_break();
        }
        self.hunks.push(Hunk {
            lines: first..self.lines.len(),
            old_start: heading.old.start,
            new_start: heading.new.start,
            heading: heading.rest,
            header,
        });
    }

    /// "\ No newline at end of file" is about the line before it.
    fn end_without_break(&mut self) {
        if let Some(line) = self.lines.last_mut() {
            line.unended = true;
        }
    }
}
