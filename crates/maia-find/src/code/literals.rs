//! What can be told about a regular expression without running it.

/// Literal text that every match of `pattern` holds: for each branch of an `a|b` at the top, its
/// longest run of plain characters that no quantifier makes optional. `None` when a branch has
/// no run of three or more, since shorter ones are in every file.
pub(crate) fn required(pattern: &str) -> Option<Vec<String>> {
    if sets_flags(pattern) {
        return None;
    }
    let mut out = Vec::new();
    for branch in branches(pattern) {
        let best = runs(branch).into_iter().max_by_key(String::len)?;
        if best.chars().count() < 3 {
            return None;
        }
        out.push(best);
    }
    Some(out)
}

/// Whether flags are set inside `pattern`, which can change what its letters mean.
fn sets_flags(pattern: &str) -> bool {
    pattern
        .split("(?")
        .skip(1)
        .any(|rest| !rest.starts_with([':', 'P', '<']))
}

/// Whether no match of `pattern` can go past the end of a line. Then lines can be tried one at a
/// time, and most never have to be. True is certain; what is hard to tell is left to the slow way.
pub(crate) fn within_a_line(pattern: &str) -> bool {
    // A class of everything but a few characters has the line's end in it, and one with a name may.
    if sets_flags(pattern) || pattern.contains("[^") || pattern.contains("[:") {
        return false;
    }
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        let safe = match c {
            // Escapes that stand for the line's end or a class with it, for a character by its
            // number, and for the ends of the whole text. A range may begin at a tab, below it.
            '\\' => match chars.next() {
                None | Some('s' | 'W' | 'D' | 'n' | 'x' | 'u' | 'U' | 'A' | 'z') => false,
                Some('t' | 'a') => chars.peek() != Some(&'-'),
                Some(_) => true,
            },
            c => !c.is_control(),
        };
        if !safe {
            return false;
        }
    }
    true
}

/// The branches of an `a|b` that is in no group.
fn branches(pattern: &str) -> Vec<&str> {
    let (mut out, mut from, mut depth) = (Vec::new(), 0, 0_i32);
    let mut at = 0;
    while let Some(c) = char_at(pattern, at) {
        let next = after(pattern, at);
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => {
                out.push(pattern.get(from..at).unwrap_or_default());
                from = next;
            }
            _ => {}
        }
        at = next;
    }
    out.push(pattern.get(from..).unwrap_or_default());
    out
}

/// The runs of characters a match of `branch` must have.
fn runs(branch: &str) -> Vec<String> {
    let (mut out, mut run) = (Vec::new(), String::new());
    let mut at = 0;
    while let Some(c) = char_at(branch, at) {
        let mut next = after(branch, at);
        let plain = match c {
            '\\' => char_at(branch, at + 1).filter(|c| !c.is_alphanumeric()),
            '(' => {
                next = group_end(branch, at);
                None
            }
            '{' => {
                next = branch
                    .get(at..)
                    .and_then(|rest| rest.find('}'))
                    .map_or(branch.len(), |end| at + end + 1);
                None
            }
            '[' | '.' | '^' | '$' | '|' | ')' | '*' | '+' | '?' => None,
            c => Some(c),
        };
        // A character that a quantifier follows may be left out or repeated.
        let counted = matches!(char_at(branch, next), Some('*' | '?' | '{'));
        match plain {
            Some(c) if !counted => run.push(c),
            _ => out.extend((!run.is_empty()).then(|| std::mem::take(&mut run))),
        }
        at = next;
    }
    out.push(run);
    out
}

fn char_at(text: &str, at: usize) -> Option<char> {
    text.get(at..)?.chars().next()
}

/// Where what begins at `at` ends: an escape and a class are one thing.
fn after(pattern: &str, at: usize) -> usize {
    let length = |at| char_at(pattern, at).map_or(0, char::len_utf8);
    match char_at(pattern, at) {
        Some('\\') => at + 1 + length(at + 1) + belongs(pattern, at + 1),
        Some('[') => {
            let mut inside = at + 1;
            if char_at(pattern, inside) == Some('^') {
                inside += 1;
            }
            if char_at(pattern, inside) == Some(']') {
                inside += 1;
            }
            loop {
                match char_at(pattern, inside) {
                    None => return pattern.len(),
                    Some(']') => return inside + 1,
                    Some('\\') => inside += 1 + length(inside + 1),
                    // One in the other, as in `[[:alpha:]_]`.
                    Some('[') => inside = after(pattern, inside),
                    Some(c) => inside += c.len_utf8(),
                }
            }
        }
        _ => at + length(at),
    }
}

/// How much after the letter at `at` of an escape belongs to it and is no text: the digits of a
/// character by its number, or the one letter for a kind of them. In braces it is told by those.
fn belongs(pattern: &str, at: usize) -> usize {
    let count = match char_at(pattern, at) {
        Some('x') => 2,
        Some('u') => 4,
        Some('U') => 8,
        Some('p' | 'P') => {
            let kind = char_at(pattern, at + 1).filter(char::is_ascii_alphabetic);
            return usize::from(kind.is_some());
        }
        _ => return 0,
    };
    let is_whole = pattern
        .get(at + 1..at + 1 + count)
        .is_some_and(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()));
    if is_whole { count } else { 0 }
}

/// Where the group that opens at `at` ends.
fn group_end(branch: &str, mut at: usize) -> usize {
    let mut depth = 0;
    while let Some(c) = char_at(branch, at) {
        at = after(branch, at);
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_an_expression_needs() {
        for (pattern, needs) in [
            ("needle", Some("needle")),
            (r"struct\s+Foo\w*", Some("struct")),
            (r"fn \w+_parse\(", Some("_parse(")),
            ("colou?r", Some("colo")),
            ("abc|defg", Some("abc|defg")),
            (r"(get|set)Value", Some("Value")),
            (r"\d{4}-\d{2}", None),
            ("ab|[a-z]+", None),
            (r"a\.b\.c", Some("a.b.c")),
            ("x{2}yzw", Some("yzw")),
            ("x{2}yz", None),
            (r"[]abc]def", Some("def")),
            (r"\x1b\[31m", Some("[31m")),
            (r"\x41bcd|\u00e9t\u00e9s|\U0001f600", None),
            (r"\u{e9}def?ghi", Some("ghi")),
            (r"\pLabcd|\PLabce", Some("abcd|abce")),
            (r"\p{L}abcd", Some("abcd")),
            (r"[a\]xyzw]def", Some("def")),
            (r"[[:alpha:]xyz]end", Some("end")),
            ("abcd+", Some("abcd")),
            ("(?i)needle", None),
            (r"a\*b\?*cde", Some("cde")),
            ("ärger", Some("ärger")),
            ("(?:a|b)cdef", Some("cdef")),
            ("abc\\", Some("abc")),
            ("(a)bcd|efgh", Some("bcd|efgh")),
            ("a(b|c)|def", None),
        ] {
            let found = required(pattern).map(|all| all.join("|"));
            assert_eq!(found.as_deref(), needs, "{pattern}");
        }
    }

    #[test]
    fn which_expressions_stay_in_a_line() {
        for pattern in [
            "a.*b",
            r"^\w+\($",
            r"[a-z]+\d",
            r"a\.b",
            "é",
            r"(?:a|b)\S\tc",
        ] {
            assert!(within_a_line(pattern), "{pattern}");
        }
        for pattern in [
            r"a\sb",
            "[^a]",
            r"\W",
            r"a\nb",
            "(?s)a.b",
            r"\x0a",
            r"\Aa",
            "a\nb",
            r"[\t-z]",
            "[[:space:]]",
        ] {
            assert!(!within_a_line(pattern), "{pattern}");
        }
    }
}
