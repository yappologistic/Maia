//! Long lines broken into rows of a certain width, for a font whose letters are all as wide.

use maia_base::text::columns;

use crate::lines::{Lines, shown};

/// Where the rows of a line begin, but for the first one: after the last space that fits, or
/// within a word that is longer than a row.
pub fn breaks(line: &str, width: usize) -> impl Iterator<Item = usize> {
    let mut letters = line.char_indices();
    // The columns up to here in this row, and up to the end of its last space.
    let (mut used, mut start) = (0, 0);
    let mut space = None;
    std::iter::from_fn(move || {
        for (at, letter) in letters.by_ref() {
            let wide = columns(letter);
            let is_over = used + wide > width && at > start;
            if is_over {
                let (end, before) = space.take().unwrap_or((at, used));
                used -= before;
                start = end;
            }
            used += wide;
            if letter == ' ' {
                space = Some((at + 1, used));
            }
            if is_over {
                return Some(start);
            }
        }
        None
    })
}

/// All rows of a text.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The line of each one, and the byte of its shown form where it begins.
    rows: Vec<(u32, u32)>,
}

impl Rows {
    /// Breaks every line, as it is [`shown`], after at most `width` columns.
    pub fn new(lines: &Lines, width: usize) -> Self {
        let mut rows = Vec::with_capacity(lines.len());
        for (number, line) in lines.iter().enumerate() {
            let number = number as u32;
            rows.push((number, 0));
            rows.extend(breaks(&shown(line), width).map(|start| (number, start as u32)));
        }
        Self { rows }
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The line that a row is of, and the bytes of the shown line where it begins and ends. It
    /// goes to the end of the line when there is no other row of it.
    pub fn at(&self, row: usize) -> Option<(usize, usize, Option<usize>)> {
        let (line, start) = *self.rows.get(row)?;
        let next = self.rows.get(row + 1).filter(|(next, _)| *next == line);
        Some((
            line as usize,
            start as usize,
            next.map(|(_, end)| *end as usize),
        ))
    }

    /// The row that a byte of a shown line is in.
    pub fn row_of(&self, line: usize, byte: usize) -> usize {
        let place = (line as u32, byte as u32);
        self.rows
            .partition_point(|row| *row <= place)
            .saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_break_after_spaces_or_within_long_words() {
        let rows = |line: &str, width| {
            let ends: Vec<_> = breaks(line, width).chain([line.len()]).collect();
            let starts = std::iter::once(0).chain(ends.clone());
            let rows = starts
                .zip(ends)
                .map(|(start, end)| line.get(start..end).unwrap().to_owned());
            rows.collect::<Vec<_>>()
        };
        assert_eq!(rows("one two three", 8), ["one two ", "three"]);
        assert_eq!(rows("one two three", 7), ["one ", "two ", "three"]);
        assert_eq!(rows("abcdefgh ij", 3), ["abc", "def", "gh ", "ij"]);
        assert_eq!(rows("漢字漢 a", 4), ["漢字", "漢 a"]);
        assert_eq!(rows("漢", 1), ["漢"], "wider than a row");
        assert_eq!(rows("a b", 0), ["a", " ", "b"]);
        assert_eq!(rows("a longword b", 5), ["a ", "longw", "ord b"]);
        assert_eq!(rows("", 5), [""]);
    }

    #[test]
    fn a_text_has_the_rows_of_all_its_lines() {
        let rows = Rows::new(&Lines::new("one two\n\n\tab"), 4);
        let all: Vec<_> = (0..rows.len()).map_while(|row| rows.at(row)).collect();
        let expected = [
            (0, 0, Some(4)),
            (0, 4, None),
            (1, 0, None),
            // The tab is four spaces.
            (2, 0, Some(4)),
            (2, 4, None),
        ];
        assert_eq!(all, expected);
        assert_eq!(
            [rows.row_of(0, 3), rows.row_of(0, 4), rows.row_of(1, 0)],
            [0, 1, 2]
        );
        assert_eq!([rows.row_of(2, 9), rows.row_of(0, 99)], [4, 1]);
        assert!(rows.at(5).is_none() && Rows::default().is_empty());
    }
}
