//! Code in colour: what each part of a line is, and how it is drawn.

use std::ops::Range;
use std::path::Path;

use maia_text::language::language_for;
use maia_ui::Look;
use rune::{Color, Span};
use rune_highlights::{Highlighter, Lang};

/// More text than this stays in one colour, so that it is there at once.
const MOST: usize = 512 << 10;

/// What a part of a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Keyword,
    Kind,
    Text,
    Comment,
    Number,
    Function,
    Property,
    Meta,
}

impl Part {
    /// By the name of a token, such as "keyword.control".
    fn named(name: &str) -> Option<Self> {
        let first = name.split('.').next().unwrap_or(name);
        Some(match first {
            "keyword" => Self::Keyword,
            "type" | "constructor" | "namespace" | "tag" => Self::Kind,
            "string" | "character" => Self::Text,
            "comment" => Self::Comment,
            "number" | "boolean" | "constant" => Self::Number,
            "function" | "method" | "title" => Self::Function,
            "property" | "attribute" | "label" => Self::Property,
            "preproc" | "meta" | "macro" | "embedded" => Self::Meta,
            _ => return None,
        })
    }

    fn color(self, look: &Look) -> Color {
        let code = &look.colors.code;
        match self {
            Self::Keyword => code.keyword,
            Self::Kind => code.kind,
            Self::Text => code.string,
            Self::Comment => code.comment,
            Self::Number => code.number,
            Self::Function => code.function,
            Self::Property => code.property,
            Self::Meta => code.meta,
        }
    }
}

/// A stretch of a line that is one thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tint {
    range: Range<u32>,
    part: Part,
}

/// What the parts of `lines` are, line by line. Empty for a file in no known language and for a
/// very long one.
pub fn tints<'a>(path: &Path, lines: impl Iterator<Item = impl AsRef<str>> + 'a) -> Vec<Vec<Tint>> {
    let mut all = String::new();
    let mut starts = Vec::new();
    for line in lines {
        starts.push(all.len());
        all.push_str(line.as_ref());
        all.push('\n');
        if all.len() > MOST {
            return Vec::new();
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let first = all.lines().next().unwrap_or_default();
    let Some(language) = language_for(&name, first).and_then(Lang::from_name) else {
        return Vec::new();
    };
    let mut tints = vec![Vec::new(); starts.len()];
    for (range, token) in Highlighter::new().highlight(language, &all) {
        let Some(part) = Part::named(token.name()) else {
            continue;
        };
        // A comment may go on for many lines.
        let mut line = starts.partition_point(|&start| start <= range.start);
        line = line.saturating_sub(1);
        while let (Some(&start), Some(line_tints)) = (starts.get(line), tints.get_mut(line)) {
            if start >= range.end {
                break;
            }
            let end = starts.get(line + 1).map_or(all.len(), |next| *next) - 1;
            let (from, to) = (range.start.max(start), range.end.min(end));
            if from < to {
                let range = (from - start) as u32..(to - start) as u32;
                line_tints.push(Tint { range, part });
            }
            line += 1;
        }
    }
    tints
}

/// How a line is drawn: its `tints`, and a ground of `mark` under the parts in `marked`.
pub fn spans(look: &Look, tints: &[Tint], marked: &[Range<usize>], mark: Color) -> Vec<Span> {
    let mut spans = Vec::with_capacity(tints.len() + marked.len());
    // Cut where either begins or ends, so that no two of them overlap.
    let mut cuts: Vec<usize> = Vec::with_capacity(2 * (tints.len() + marked.len()));
    cuts.extend(tints.iter().flat_map(|tint| {
        let Range { start, end } = tint.range;
        [start as usize, end as usize]
    }));
    cuts.extend(marked.iter().flat_map(|range| [range.start, range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let mut tints = tints.iter().peekable();
    let mut marked = marked.iter().peekable();
    for (from, to) in cuts.iter().zip(cuts.iter().skip(1)) {
        let (from, to) = (*from, *to);
        while tints
            .next_if(|tint| tint.range.end as usize <= from)
            .is_some()
        {}
        while marked.next_if(|range| range.end <= from).is_some() {}
        let tint = tints
            .peek()
            .filter(|tint| tint.range.start as usize <= from);
        let is_marked = marked.peek().is_some_and(|range| range.start <= from);
        if tint.is_none() && !is_marked {
            continue;
        }
        let mut span = Span::new(from, to);
        if let Some(tint) = tint {
            span = span.color(tint.part.color(look));
        }
        if is_marked {
            span = span.bg(mark, 0.0);
        }
        spans.push(span);
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_told_their_parts() {
        let lines = ["/* one", "two */ let a = 1;"];
        let found = tints(Path::new("a.rs"), lines.iter());
        let part = |range: Range<u32>, part| Tint { range, part };
        assert_eq!(found[0], [part(0..6, Part::Comment)]);
        assert_eq!(found[1][0], part(0..7, Part::Comment));
        // The space after a word goes with it.
        assert!(found[1].contains(&part(7..11, Part::Keyword)));
        assert!(found[1].contains(&part(15..16, Part::Number)));
        let unheard = tints(Path::new("a.unheard"), lines.iter());
        assert_eq!(unheard.len(), 0);
    }

    #[test]
    fn marks_and_colours_do_not_overlap() {
        let look = Look::new(maia_theme::following("", false).colors());
        let tint = |range| Tint {
            range,
            part: Part::Keyword,
        };
        let both = spans(
            &look,
            &[tint(0..4), tint(6..8)],
            &[2..7, 9..10],
            look.colors.good,
        );
        let ranges: Vec<_> = both.iter().map(|span| (span.start, span.end)).collect();
        assert_eq!(ranges, [(0, 2), (2, 4), (4, 6), (6, 7), (7, 8), (9, 10)]);
        let marked: Vec<_> = both.iter().map(|span| span.bg.is_some()).collect();
        assert_eq!(marked, [false, true, true, true, false, true]);
    }
}
