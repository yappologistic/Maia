//! Which words of a line changed.

use std::ops::Range;

/// Two lines are compared word by word up to this many pairs of words, a thousandth of a
/// second's work. Past it, everything between their common beginning and end counts as changed.
const MOST_PAIRS: usize = 40_000;

/// The parts of `line` that are not in `other`, in order. Empty when the two have too little in
/// common for that to say anything.
pub(super) fn changed(line: &str, other: &str) -> Vec<Range<usize>> {
    let (mine, theirs) = (split(line), split(other));
    let same = |pair: &(&Range<usize>, &Range<usize>)| {
        line.get(pair.0.clone()) == other.get(pair.1.clone())
    };
    let start = mine.iter().zip(&theirs).take_while(same).count();
    let (mine, theirs) = (
        mine.get(start..).unwrap_or_default(),
        theirs.get(start..).unwrap_or_default(),
    );
    let end = mine
        .iter()
        .rev()
        .zip(theirs.iter().rev())
        .take_while(same)
        .count();
    let mine = mine.get(..mine.len() - end).unwrap_or_default();
    let theirs = theirs.get(..theirs.len() - end).unwrap_or_default();
    let word = |text, at: &Range<usize>| str::get(text, at.clone()).unwrap_or_default().to_owned();
    let kept = if mine.len() * theirs.len() <= MOST_PAIRS {
        let a: Vec<String> = mine.iter().map(|at| word(line, at)).collect();
        let b: Vec<String> = theirs.iter().map(|at| word(other, at)).collect();
        in_common(&a, &b)
    } else {
        vec![false; mine.len()]
    };
    let gone = mine.iter().zip(&kept).filter(|(_, kept)| !**kept);
    let ranges = join(line, gone.map(|(at, _)| at.clone()));
    let touched: usize = ranges.iter().map(ExactSizeIterator::len).sum();
    let written = line.trim().len();
    // Half a dozen letters that happen to be the same are no reason to pick a line apart.
    if touched * 5 > written * 4 {
        return Vec::new();
    }
    ranges
}

/// Words, runs of spaces, and every other character on its own.
fn split(line: &str) -> Vec<Range<usize>> {
    #[derive(PartialEq, Clone, Copy)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let mut parts: Vec<Range<usize>> = Vec::new();
    let mut before = Class::Other;
    for (at, c) in line.char_indices() {
        let class = if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        };
        let end = at + c.len_utf8();
        match parts.last_mut() {
            Some(last) if class == before && class != Class::Other => last.end = end,
            _ => parts.push(at..end),
        }
        before = class;
    }
    parts
}

/// For each of `mine`, whether it is part of the longest run of words the two share in order.
fn in_common(mine: &[String], theirs: &[String]) -> Vec<bool> {
    let width = theirs.len() + 1;
    // The longest shared run from each pair of places on.
    let mut longest = vec![0_u32; (mine.len() + 1) * width];
    let at = |i: usize, j: usize| i * width + j;
    let of = |longest: &[u32], i, j| longest.get(at(i, j)).copied().unwrap_or(0);
    for (i, a) in mine.iter().enumerate().rev() {
        for (j, b) in theirs.iter().enumerate().rev() {
            let best = if a == b {
                of(&longest, i + 1, j + 1) + 1
            } else {
                of(&longest, i + 1, j).max(of(&longest, i, j + 1))
            };
            if let Some(place) = longest.get_mut(at(i, j)) {
                *place = best;
            }
        }
    }
    let mut kept = vec![false; mine.len()];
    let (mut i, mut j) = (0, 0);
    while let (Some(a), Some(b)) = (mine.get(i), theirs.get(j)) {
        if a == b {
            if let Some(kept) = kept.get_mut(i) {
                *kept = true;
            }
            (i, j) = (i + 1, j + 1);
        } else if of(&longest, i + 1, j) >= of(&longest, i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    kept
}

/// Joins ranges that touch, or that only spaces lie between.
fn join(line: &str, ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last)
                if line
                    .get(last.end..range.start)
                    .is_some_and(|between| between.trim().is_empty()) =>
            {
                last.end = range.end;
            }
            _ => joined.push(range),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(line: &str, other: &str) -> Vec<String> {
        let ranges = changed(line, other);
        ranges
            .into_iter()
            .map(|at| line.get(at).unwrap().to_owned())
            .collect()
    }

    #[test]
    fn only_the_words_that_changed_are_marked() {
        let old = "let total = count(files) + 1;";
        let new = "let total = count_all(files) + 10;";
        assert_eq!(marked(old, new), ["count", "1"]);
        assert_eq!(marked(new, old), ["count_all", "10"]);
        assert_eq!(marked("a word here", "a word more here"), [""; 0]);
        assert_eq!(marked("a word more here", "a word here"), ["more "]);
        assert_eq!(marked("one two three four", "one 2 3 four"), ["two three"]);
        assert_eq!(
            marked("caf\u{e9} au lait x", "caf\u{e9} au th\u{e9} x"),
            ["lait"]
        );
    }

    #[test]
    fn lines_with_nothing_in_common_are_not_picked_apart() {
        assert_eq!(marked("return Err(error);", "let x = 5;"), [""; 0]);
        assert_eq!(marked("same", "same"), [""; 0]);
        assert_eq!(marked("", "something"), [""; 0]);
    }

    #[test]
    fn a_very_long_line_costs_little() {
        let old = "word ".repeat(100_000);
        let new = format!("other {old}{old} end");
        let begun = std::time::Instant::now();
        let _ = changed(&old, &new);
        assert!(begun.elapsed().as_secs() < 2);
    }
}
