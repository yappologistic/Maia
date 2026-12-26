//! Shell patterns for file names: `*`, `?` and classes (`[abc]`, `[a-z]`, `[!a]`), as the
//! MIME database and the file filters of applications use them.

#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// Any run of characters, also none.
    Run,
    One,
    Char(char),
    /// Ranges, and whether they are what the character must not be in.
    Class(Vec<(char, char)>, bool),
}

/// A pattern, taken apart once for many names. It tells upper from lower case.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Glob(Vec<Part>);

impl Glob {
    /// Reads a pattern. A bracket that opens no class stands for itself.
    pub(crate) fn new(pattern: &str) -> Self {
        let mut parts = Vec::new();
        let mut rest = pattern;
        while let Some(first) = rest.chars().next() {
            let after = rest.get(first.len_utf8()..).unwrap_or_default();
            rest = after;
            parts.push(match first {
                // Several in a row say the same as one, and would only cost time.
                '*' if parts.last() == Some(&Part::Run) => continue,
                '*' => Part::Run,
                '?' => Part::One,
                '[' => match class(after) {
                    Some((class, after)) => {
                        rest = after;
                        class
                    }
                    None => Part::Char('['),
                },
                other => Part::Char(other),
            });
        }
        Self(parts)
    }

    /// Whether the whole of `name` is what the pattern says.
    pub(crate) fn matches(&self, name: &str) -> bool {
        // Most names already differ in their first or last character.
        let differs = |part: Option<&Part>, c: Option<char>| match part {
            Some(Part::Run) | None => false,
            Some(part) => c.is_none_or(|c| !part.takes(c)),
        };
        if differs(self.0.last(), name.chars().next_back())
            || differs(self.0.first(), name.chars().next())
        {
            return false;
        }
        let mut at = 0;
        let mut rest = name.chars();
        // Where the last run began, to let it take one more character when what follows fails.
        let mut again: Option<(usize, std::str::Chars<'_>)> = None;
        loop {
            let part = self.0.get(at);
            if part == Some(&Part::Run) {
                at += 1;
                if at == self.0.len() {
                    return true;
                }
                again = Some((at, rest.clone()));
                continue;
            }
            match (part, rest.next()) {
                (None, None) => return true,
                (Some(part), Some(c)) if part.takes(c) => at += 1,
                // Whatever the run takes more leaves even less of the name.
                (_, None) => return false,
                (_, Some(_)) => {
                    let Some((after, from)) = &mut again else {
                        return false;
                    };
                    from.next();
                    at = *after;
                    rest = from.clone();
                }
            }
        }
    }
}

impl Part {
    fn takes(&self, c: char) -> bool {
        match self {
            Self::Run => false,
            Self::One => true,
            Self::Char(own) => *own == c,
            Self::Class(ranges, except) => {
                ranges.iter().any(|(from, to)| (*from..=*to).contains(&c)) != *except
            }
        }
    }
}

/// The class whose `[` stands before `text`, and what is after it.
fn class(text: &str) -> Option<(Part, &str)> {
    let mut chars = text.chars().peekable();
    let except = matches!(chars.peek(), Some('!' | '^'));
    if except {
        chars.next();
    }
    let mut ranges = Vec::new();
    while let Some(from) = chars.next() {
        // A bracket right at the start is one of the characters.
        if from == ']' && !ranges.is_empty() {
            let left: usize = chars.map(char::len_utf8).sum();
            let after = text.get(text.len() - left..)?;
            return Some((Part::Class(ranges, except), after));
        }
        let mut ahead = chars.clone();
        let to = match (ahead.next(), ahead.next()) {
            (Some('-'), Some(to)) if to != ']' => {
                chars = ahead;
                to
            }
            _ => from,
        };
        ranges.push((from, to));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::Glob;

    #[test]
    fn patterns_are_read_as_a_shell_does() {
        let yes = [
            ("*.[pP][nN][gG]", "Shot.PnG"),
            ("*", ""),
            ("*", "anything"),
            ("?.txt", "é.txt"),
            ("report-[0-9][0-9].pdf", "report-07.pdf"),
            ("[!.]*", "visible"),
            ("*.tar.gz", "x.tar.tar.gz"),
            ("[", "["),
            ("a[]b]c", "a]c"),
            ("[a-]", "-"),
            ("*a*b*c", "xxaxxbxbxc"),
            ("**x", "x"),
            ("", ""),
        ];
        for (pattern, name) in yes {
            assert!(Glob::new(pattern).matches(name), "{pattern} {name}");
        }
        let no = [
            ("*.[pP][nN][gG]", "a.jpg"),
            ("?.txt", "ab.txt"),
            ("report-[0-9][0-9].pdf", "report-7a.pdf"),
            ("[!.]*", ".hidden"),
            ("*.tar.gz", "x.tar.gz.part"),
            ("*.PNG", "a.png"),
            ("a", ""),
            ("a", "ab"),
            ("?", ""),
            ("*a", ""),
            ("", "a"),
        ];
        for (pattern, name) in no {
            assert!(!Glob::new(pattern).matches(name), "{pattern} {name}");
        }
    }

    #[test]
    fn a_pattern_made_to_be_slow_is_not() {
        let pattern = Glob::new(&"*a".repeat(200));
        let name = "a".repeat(199) + &"b".repeat(4000);
        // Tried every way there is, this would outlast the computer. So the time to wait is long:
        // a busy one needs it.
        let (tell, told) = std::sync::mpsc::channel();
        maia_base::work::start("glob", move || {
            let _ = tell.send(pattern.matches(&name));
        });
        let found = told.recv_timeout(std::time::Duration::from_secs(20));
        assert_eq!(found, Ok(false));
    }
}
