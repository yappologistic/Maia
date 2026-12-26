/// One step of a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// This byte.
    Byte(u8),
    /// `?`: any byte but a slash.
    Any,
    /// `*`: any number of bytes, none of them a slash.
    Star,
    /// `**/`: any number of whole folders.
    Folders,
    /// `/**` at the end, or `**` alone: everything from here on.
    Rest,
    /// `[a-z]`: a byte in one of the ranges, or in none of them.
    Class { ranges: Vec<(u8, u8)>, inside: bool },
}

/// A path pattern as git reads it: `*` and `?` stop at a slash, `**` between slashes or at either
/// end crosses any number of folders, `[a-z]` and `[!x]` are classes, and a backslash takes the
/// next character as it is.
///
/// The time to match grows with the length of the pattern and of the path, never with the number
/// of ways to split them: a pattern comes from any folder a search walks into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glob {
    steps: Vec<Step>,
    /// The bytes a match ends in, when that can be told without the rest: most names fail here.
    ends: Vec<u8>,
    /// The pattern is one `*` followed by `ends`, or `ends` alone.
    simple: Option<bool>,
}

impl Glob {
    /// Reads `pattern`. Every text is a pattern: a bracket that never closes stands for itself.
    pub fn new(pattern: &[u8]) -> Self {
        let steps = steps(pattern);
        let mut ends: Vec<u8> = steps
            .iter()
            .rev()
            .map_while(|step| match step {
                Step::Byte(byte) => Some(*byte),
                _ => None,
            })
            .collect();
        ends.reverse();
        let simple = match steps.split_at(steps.len() - ends.len()).0 {
            [] => Some(false),
            [Step::Star] => Some(true),
            _ => None,
        };
        Self {
            steps,
            ends,
            simple,
        }
    }

    /// Whether the whole of `text` fits.
    pub fn matches(&self, text: &[u8]) -> bool {
        let Some(before) = text.strip_suffix(&*self.ends) else {
            return false;
        };
        match self.simple {
            Some(false) => before.is_empty(),
            Some(true) => !before.contains(&b'/'),
            None => self.walk(text),
        }
    }

    /// Goes through pattern and text once, going back only to the last star, or when that is used
    /// up to the last `**/`. An earlier star never has to be tried again: what follows it was
    /// found at the first place it could be, which leaves the most room for the rest.
    fn walk(&self, text: &[u8]) -> bool {
        let (mut at, mut step) = (0, 0);
        // Where to go on from: the step after the star, and the text it has not taken yet.
        let mut star: Option<(usize, usize)> = None;
        let mut folders: Option<(usize, usize)> = None;
        loop {
            let here = text.get(at).copied();
            let fits = match (self.steps.get(step), here) {
                (None, None) | (Some(Step::Rest), _) => return true,
                (Some(Step::Star), _) => {
                    step += 1;
                    star = Some((step, at));
                    continue;
                }
                (Some(Step::Folders), _) => {
                    step += 1;
                    folders = Some((step, at));
                    star = None;
                    continue;
                }
                (Some(Step::Byte(byte)), Some(here)) => *byte == here,
                (Some(Step::Any), Some(here)) => here != b'/',
                (Some(Step::Class { ranges, inside }), Some(here)) => {
                    let found = ranges.iter().any(|&(from, to)| from <= here && here <= to);
                    here != b'/' && found == *inside
                }
                (None, Some(_)) | (Some(_), None) => false,
            };
            if fits {
                at += 1;
                step += 1;
                continue;
            }
            if let Some((next, taken)) = star
                && text.get(taken).is_some_and(|&byte| byte != b'/')
            {
                star = Some((next, taken + 1));
                (step, at) = (next, taken + 1);
                continue;
            }
            // The next folder further in.
            let Some((next, from)) = folders else {
                return false;
            };
            let rest = text.get(from..).unwrap_or_default();
            let Some(slash) = memchr::memchr(b'/', rest) else {
                return false;
            };
            star = None;
            folders = Some((next, from + slash + 1));
            (step, at) = (next, from + slash + 1);
        }
    }
}

fn steps(pattern: &[u8]) -> Vec<Step> {
    let mut out = Vec::with_capacity(pattern.len());
    let mut at = 0;
    while let Some(&byte) = pattern.get(at) {
        let rest = pattern.get(at + 1..).unwrap_or_default();
        at += 1;
        match byte {
            b'*' => {
                let more = rest.iter().take_while(|&&byte| byte == b'*').count();
                let after = rest.get(more).copied();
                let begins = at == 1 || pattern.get(at - 2) == Some(&b'/');
                at += more;
                match after {
                    None if more > 0 && begins => out.push(Step::Rest),
                    Some(b'/') if more > 0 && begins => {
                        at += 1;
                        // A second one in a row says nothing new.
                        if out.last() != Some(&Step::Folders) {
                            out.push(Step::Folders);
                        }
                    }
                    _ => out.push(Step::Star),
                }
            }
            b'?' => out.push(Step::Any),
            b'\\' => {
                at += usize::from(!rest.is_empty());
                out.push(Step::Byte(rest.first().copied().unwrap_or(byte)));
            }
            b'[' => match class(rest) {
                Some((class, length)) => {
                    out.push(class);
                    at += length;
                }
                None => out.push(Step::Byte(byte)),
            },
            _ => out.push(Step::Byte(byte)),
        }
    }
    out
}

/// The class whose text, after its `[`, begins `rest`, and how long that is. `None` when it never
/// closes.
fn class(rest: &[u8]) -> Option<(Step, usize)> {
    let outside = matches!(rest.first(), Some(b'!' | b'^'));
    let mut at = usize::from(outside);
    let start = at;
    let mut ranges = Vec::new();
    // A closing bracket in the first place is a member.
    while *rest.get(at)? != b']' || at == start {
        let mut from = *rest.get(at)?;
        if from == b'\\' {
            at += 1;
            from = *rest.get(at)?;
        }
        if rest.get(at + 1) == Some(&b'-') && *rest.get(at + 2)? != b']' {
            ranges.push((from, *rest.get(at + 2)?));
            at += 3;
        } else {
            ranges.push((from, from));
            at += 1;
        }
    }
    let class = Step::Class {
        ranges,
        inside: !outside,
    };
    Some((class, at + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(pattern: &str, text: &str) -> bool {
        Glob::new(pattern.as_bytes()).matches(text.as_bytes())
    }

    #[test]
    fn globs_as_git_reads_them() {
        for (pattern, yes, no) in [
            ("*.rs", "main.rs", "src/main.rs"),
            ("src/**/*.rs", "src/a/b/main.rs", "srcs/main.rs"),
            ("src/**/*.rs", "src/main.rs", "src/main.rst"),
            ("**/build", "x/y/build", "x/ybuild"),
            ("**/build", "build", "build/x"),
            ("docs/**", "docs/a/b", "docsx/a"),
            ("f[a-c]?.txt", "fbz.txt", "fdz.txt"),
            ("f[!a-c]?.txt", "fdz.txt", "fbz.txt"),
            ("[]x]", "]", "y"),
            ("[a", "[a", "a"),
            ("\\*lit", "*lit", "xlit"),
            ("a**b", "axxb", "ax/xb"),
            ("a*b*c", "abxbxc", "abxbx"),
            ("*a/b*", "xa/bx", "xa/y/b"),
            ("a?c", "abc", "a/c"),
            ("a[!b]c", "axc", "a/c"),
            ("**/a/**/b*c", "x/a/y/a/b/bxc", "x/a/b/x"),
            ("**/**/x", "x", "xx"),
            ("", "", "a"),
        ] {
            assert!(fits(pattern, yes), "{pattern} {yes}");
            assert!(!fits(pattern, no), "{pattern} {no}");
        }
    }

    /// Tries every way to split the text: slow and plainly right.
    fn plain(steps: &[Step], text: &[u8]) -> bool {
        let Some((step, rest)) = steps.split_first() else {
            return text.is_empty();
        };
        match step {
            Step::Rest => true,
            Step::Star => (0..=text.len())
                .take_while(|&n| !text[..n].contains(&b'/'))
                .any(|n| plain(rest, &text[n..])),
            Step::Folders => (0..=text.len())
                .filter(|&n| n == 0 || text[n - 1] == b'/')
                .any(|n| plain(rest, &text[n..])),
            Step::Byte(b) => text.first() == Some(b) && plain(rest, &text[1..]),
            Step::Any => text.first().is_some_and(|&b| b != b'/') && plain(rest, &text[1..]),
            Step::Class { ranges, inside } => {
                text.first().is_some_and(|&b| {
                    b != b'/' && ranges.iter().any(|r| r.0 <= b && b <= r.1) == *inside
                }) && plain(rest, &text[1..])
            }
        }
    }

    #[test]
    fn it_agrees_with_trying_everything() {
        // Short patterns and texts over a few characters hold every way for stars to compete.
        let mut seed = 7_u64;
        let mut next = |among: &[u8]| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            among[(seed >> 33) as usize % among.len()]
        };
        for _ in 0..200_000 {
            let pattern: Vec<u8> = (0..next(b"\x01\x03\x05\x08"))
                .map(|_| next(b"***/ab?"))
                .collect();
            let text: Vec<u8> = (0..next(b"\x00\x02\x05\x09"))
                .map(|_| next(b"/aab"))
                .collect();
            let glob = Glob::new(&pattern);
            assert_eq!(
                glob.matches(&text),
                plain(&glob.steps, &text),
                "{} {}",
                String::from_utf8_lossy(&pattern),
                String::from_utf8_lossy(&text)
            );
        }
    }

    #[test]
    fn many_stars_do_not_take_for_ever() {
        let pattern = "a*".repeat(60) + "b";
        let text = "a".repeat(4000);
        let started = std::time::Instant::now();
        assert!(!fits(&pattern, &text));
        assert!(!fits(&("**/a*".repeat(30) + "b/x"), &"a/".repeat(2000)));
        assert!(started.elapsed().as_secs() < 2);
    }
}
