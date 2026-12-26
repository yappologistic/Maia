use super::matcher::{Matcher, Span, is_apart, line_around};

/// The comment tags the finder of things left to do lists.
pub const TODO_TAGS: [&str; 4] = ["TODO", "FIXME", "HACK", "XXX"];

/// Bytes of a line kept to show.
const LONGEST: usize = 240;

/// Bytes kept before the first match when a long line is cut.
const LEAD: usize = 40;

/// One matching line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// From 1.
    pub line: u32,
    /// The line without its indentation, cut around the match when long.
    pub text: String,
    /// Where the matches are in `text`.
    pub spans: Vec<Span>,
    /// Whether something was cut off before and after.
    pub cut: (bool, bool),
    /// The line before, when it holds anything.
    pub before: Option<String>,
    /// The line after, when it holds anything.
    pub after: Option<String>,
}

/// The lines of `text` that match, with their neighbours: at most `limit` of them, and how many
/// there are. `also`, when given, has to match on the line too.
pub fn hits_in(
    text: &str,
    matcher: &Matcher,
    also: Option<&Matcher>,
    limit: usize,
) -> (Vec<Hit>, usize) {
    let mut spans = Vec::new();
    matcher.find(text, &mut spans);
    let bytes = text.as_bytes();
    let (mut hits, mut total) = (Vec::new(), 0);
    let (mut line, mut counted) = (1_u32, 0);
    let mut spans = spans.into_iter().peekable();
    let (mut here, mut extra) = (Vec::new(), Vec::new());
    while let Some(first) = spans.next() {
        let (start, end) = line_around(bytes, first.0);
        here.clear();
        here.push((first.0, first.1.min(end)));
        while let Some(next) = spans.next_if(|next| next.0 < end) {
            here.push((next.0, next.1.min(end)));
        }
        if let Some(also) = also {
            also.find(text.get(start..end).unwrap_or_default(), &mut extra);
            if extra.is_empty() {
                continue;
            }
            here.extend(extra.iter().map(|&(from, to)| (start + from, start + to)));
            here.sort_unstable();
        }
        total += 1;
        if hits.len() < limit {
            let between = bytes.get(counted..start).unwrap_or_default();
            line += memchr::memchr_iter(b'\n', between).count() as u32;
            counted = start;
            hits.push(hit(text, line, (start, end), &here));
        }
    }
    (hits, total)
}

/// The line at `start..end` of `text` made ready to show.
fn hit(text: &str, line: u32, (start, end): Span, spans: &[Span]) -> Hit {
    let whole = text.get(start..end).unwrap_or_default();
    let shown = whole.strip_suffix('\r').unwrap_or(whole);
    let line_end = start + shown.len();
    let mut from = line_end - shown.trim_start_matches([' ', '\t']).len();
    let first = spans.first().map_or(from, |span| span.0).max(from);
    let mut cut = (false, false);
    if line_end - from > LONGEST && first - from > LEAD {
        from = text.floor_char_boundary(first - LEAD);
        cut.0 = true;
    }
    let mut to = line_end;
    if to - from > LONGEST {
        to = text.floor_char_boundary(from + LONGEST);
        cut.1 = true;
    }
    let spans = spans
        .iter()
        .filter(|span| span.1 > from && span.0 < to)
        .map(|span| (span.0.max(from) - from, span.1.min(to) - from))
        .collect();
    let neighbour = |at: Option<usize>| {
        let (from, to) = line_around(text.as_bytes(), at?);
        let line = text.get(from..to)?.trim();
        let kept = line.floor_char_boundary(LONGEST);
        line.get(..kept).filter(|line| !line.is_empty())
    };
    Hit {
        line,
        text: text.get(from..to).unwrap_or_default().to_owned(),
        spans,
        cut,
        before: neighbour(start.checked_sub(1)).map(str::to_owned),
        after: neighbour((end < text.len()).then_some(end + 1)).map(str::to_owned),
    }
}

/// The tag a line carries, by its place in [`TODO_TAGS`], and what the line says after it:
/// "// FIXME(name): on Mondays" gives 1 and "on Mondays".
pub fn todo_tag(line: &str) -> Option<(usize, &str)> {
    let first = |tag: &str| {
        line.match_indices(tag)
            .map(|(at, _)| at)
            .find(|&at| is_apart(line.as_bytes(), at, at + tag.len()))
    };
    let (at, which, tag) = TODO_TAGS
        .iter()
        .enumerate()
        .filter_map(|(which, tag)| Some((first(tag)?, which, tag)))
        .min()?;
    let mut rest = line.get(at + tag.len()..)?;
    // An owner or an issue in brackets, then the colon.
    if rest.starts_with('(')
        && let Some((_, after)) = rest.split_once(')')
    {
        rest = after;
    }
    let rest = rest
        .trim_start_matches([':', '-', ' ', '\t', '!'])
        .trim_end();
    let rest = rest
        .strip_suffix("*/")
        .or_else(|| rest.strip_suffix("-->"))
        .unwrap_or(rest);
    Some((which, rest.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matcher(text: &str, case: bool, word: bool, regex: bool) -> Matcher {
        Matcher::new(text, case, word, regex).unwrap()
    }

    fn lines(text: &str, matcher: &Matcher) -> Vec<u32> {
        let (hits, total) = hits_in(text, matcher, None, 100);
        assert_eq!(hits.len(), total);
        hits.iter().map(|hit| hit.line).collect()
    }

    #[test]
    fn text_words_case_and_expressions() {
        let text = "let Needle = 1;\nneedles(x);\n  NEEDLE_2 // needle\nnöt here\nÄrger, ärger\n";
        for (query, case, word, regex, found) in [
            ("needle", false, false, false, &[1, 2, 3][..]),
            ("Needle", true, false, false, &[1]),
            ("needle", false, true, false, &[1, 3]),
            ("needle", true, true, false, &[3]),
            (r"needles?\(", false, false, true, &[2]),
            (r"^\s*NEEDLE_\d", true, false, true, &[3]),
            ("ärger", false, false, false, &[5]),
            ("nöt", false, false, false, &[4]),
        ] {
            assert_eq!(
                lines(text, &matcher(query, case, word, regex)),
                found,
                "{query}"
            );
        }
        let (hits, total) = hits_in(text, &matcher("needle", false, false, false), None, 100);
        assert_eq!(total, 3);
        let third = &hits[2];
        assert_eq!(third.text, "NEEDLE_2 // needle", "without its indentation");
        let marked: Vec<&str> = third.spans.iter().map(|s| &third.text[s.0..s.1]).collect();
        assert_eq!(marked, ["NEEDLE", "needle"]);
    }

    #[test]
    fn a_hit_carries_its_neighbours_and_a_long_line_is_cut_around_it() {
        let long = format!("{}needle{}", "é".repeat(150), "y".repeat(300));
        let text =
            format!("first\r\n\tbefore it\r\n    the needle here\r\n\r\nend\n{long}\nlast\n");
        let needle = matcher("needle", false, false, false);
        let (hits, _) = hits_in(&text, &needle, None, 100);
        let [short, long] = &hits[..] else {
            panic!("{hits:?}")
        };
        assert_eq!((short.line, &*short.text), (3, "the needle here"));
        assert_eq!(short.before.as_deref(), Some("before it"));
        assert_eq!(short.after, None, "an empty neighbour is not shown");
        assert_eq!(&short.text[short.spans[0].0..short.spans[0].1], "needle");
        assert_eq!((long.line, long.cut), (6, (true, true)));
        assert!(long.text.len() <= LONGEST);
        assert_eq!(&long.text[long.spans[0].0..long.spans[0].1], "needle");
        assert_eq!(long.before.as_deref(), Some("end"));
        assert_eq!(long.after.as_deref(), Some("last"));
        let (hits, _) = hits_in("needle\nnext", &needle, None, 100);
        assert_eq!(hits[0].before, None);
        assert_eq!(hits[0].after.as_deref(), Some("next"));
    }

    #[test]
    fn a_span_past_the_cut_is_left_out() {
        let text = format!("needle {} needle", "x".repeat(2 * LONGEST));
        let (hits, _) = hits_in(&text, &matcher("needle", false, false, false), None, 9);
        assert_eq!(hits[0].spans, [(0, 6)]);
    }

    /// The short cuts taken before an expression runs must not lose a line.
    #[test]
    fn short_cuts_lose_nothing() {
        const PIECES: [&str; 16] = [
            "abc", "de", "f?", "(ab|cd)", "x+", ".*", "[a-c]", "|", r"\w", "(?:de)?", "^", "$",
            "b{2}", r"\.", "é", "D",
        ];
        const WORDS: [&str; 10] = ["abc", "de", "f", "cd", "xx", "bb", ".", "É", "D", " "];
        let pick = |all: &[&str], mut seed: usize, count: usize| -> String {
            let next = |_| {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                all[(seed >> 33) % all.len()]
            };
            (0..count).map(next).collect()
        };
        let text: Vec<String> = (0..400).map(|n| pick(&WORDS, n, 1 + n % 6)).collect();
        let whole = text.join("\n");
        for seed in 0..400 {
            let pattern = pick(&PIECES, seed, 1 + seed % 5);
            for case in [true, false] {
                let flag = if case { "" } else { "(?i)" };
                let Ok(regex) = regex_lite::Regex::new(&format!("{flag}{pattern}")) else {
                    continue;
                };
                // Letters outside ASCII are matched in any case too, which the engine can't.
                if !case && pattern.contains('é') {
                    continue;
                }
                // A match of nothing at all is none to show.
                let shows = |line: &String| regex.find_iter(line).any(|found| !found.is_empty());
                let want = text
                    .iter()
                    .zip(1..)
                    .filter(|(line, _)| shows(line))
                    .map(|(_, n)| n);
                let (hits, _) = hits_in(&whole, &matcher(&pattern, case, false, true), None, 500);
                let got = hits.iter().map(|hit| hit.line);
                assert_eq!(
                    got.collect::<Vec<u32>>(),
                    want.collect::<Vec<u32>>(),
                    "{pattern} {case}"
                );
            }
        }
    }

    #[test]
    fn lines_past_the_limit_are_counted() {
        let text = "needle\n".repeat(7);
        let (hits, total) = hits_in(&text, &matcher("needle", false, false, false), None, 3);
        assert_eq!((hits.len(), total), (3, 7));
        assert_eq!(hits[2].line, 3);
    }

    #[test]
    fn tags_in_any_style_of_comment() {
        for (line, tag) in [
            ("// TODO: fix the cap", Some((0, "fix the cap"))),
            (
                "# FIXME(ana) - wrong on Mondays",
                Some((1, "wrong on Mondays")),
            ),
            ("/* HACK: until 2.0 */", Some((2, "until 2.0"))),
            ("<!-- XXX remove -->", Some((3, "remove"))),
            ("let x = 1; // FIXME TODO both", Some((1, "TODO both"))),
            ("xTODO, TODO", Some((0, ""))),
            ("TODOS and xTODO and todo", None),
        ] {
            assert_eq!(todo_tag(line), tag);
        }
    }
}
