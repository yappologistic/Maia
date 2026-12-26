//! Choosing by a typed pattern: the names shown that fit `*.jpg`, `IMG_*` or `*.{png,jpg}`.
//! Upper and lower case are the same, as `IMG_0001.JPG` and `img_0002.jpg` are to a person.

use maia_base::say;

/// Texts that the `{a,b}` groups of one pattern make at most; groups past that stand for
/// themselves.
const MOST: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// `*`: any run of characters, also none.
    Run,
    /// `?`.
    One,
    Letter(char),
    /// `[a-z]`: a character in one of the ranges, or with `!` in none of them.
    Class(Vec<(char, char)>, bool),
}

/// A pattern for whole names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    /// One for each way to choose among the `{a,b}` groups.
    ways: Vec<Vec<Step>>,
    path: bool,
}

impl Pattern {
    /// Reads what was typed; `None` when that is nothing but blanks.
    pub fn new(typed: &str) -> Option<Self> {
        let typed = typed.trim().to_lowercase();
        (!typed.is_empty()).then(|| Self {
            path: typed.contains('/'),
            ways: spread(&typed).iter().map(|way| steps(way)).collect(),
        })
    }

    /// Whether it is about paths below the folder shown (`src/*.rs`), not names.
    pub fn is_path(&self) -> bool {
        self.path
    }

    /// Whether the whole of `name` fits, or of a path when [`is_path`](Self::is_path).
    pub fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
        self.ways.iter().any(|way| fits(way, &name))
    }
}

/// How many matched, for the person who typed `typed`.
pub fn told(matched: usize, typed: &str) -> String {
    let typed = typed.trim();
    match matched {
        0 => format!("Nothing here matches {typed}"),
        1 => format!("1 item matches {typed}"),
        n => format!("{} match {typed}", say::count(n, "item", "items")),
    }
}

/// Every text that a pattern with `{a,b}` groups stands for. A group without a comma is text.
fn spread(typed: &str) -> Vec<String> {
    let add = |ways: &mut [String], text: &str| {
        for way in ways {
            way.push_str(text);
        }
    };
    let mut ways = vec![String::new()];
    let mut rest = typed;
    while let Some((before, group, after)) = rest.split_once('{').and_then(|(before, inner)| {
        let (group, after) = inner.split_once('}')?;
        Some((before, group, after))
    }) {
        let choices: Vec<&str> = group.split(',').collect();
        add(&mut ways, before);
        if choices.len() > 1 && choices.len() * ways.len() <= MOST {
            ways = ways
                .iter()
                .flat_map(|way| choices.iter().map(move |choice| format!("{way}{choice}")))
                .collect();
        } else {
            add(&mut ways, &format!("{{{group}}}"));
        }
        rest = after;
    }
    add(&mut ways, rest);
    ways
}

fn steps(way: &str) -> Vec<Step> {
    let letters: Vec<char> = way.chars().collect();
    let mut steps = Vec::new();
    let mut rest = letters.as_slice();
    while let Some((&first, after)) = rest.split_first() {
        rest = after;
        steps.push(match first {
            // Two in a row say what one does.
            '*' if steps.last() == Some(&Step::Run) => continue,
            '*' => Step::Run,
            '?' => Step::One,
            '[' => match class(after) {
                Some((class, after)) => {
                    rest = after;
                    class
                }
                None => Step::Letter('['),
            },
            letter => Step::Letter(letter),
        });
    }
    steps
}

/// The class whose text begins behind a `[`, and what follows it. `None` when it never closes.
fn class(text: &[char]) -> Option<(Step, &[char])> {
    let (inside, mut rest) = match text {
        ['!' | '^', rest @ ..] => (false, rest),
        _ => (true, text),
    };
    let mut ranges = Vec::new();
    loop {
        rest = match rest {
            // Right behind the opening it is one of the characters.
            [']', after @ ..] if !ranges.is_empty() => {
                return Some((Step::Class(ranges, inside), after));
            }
            [from, '-', to, after @ ..] if *to != ']' => {
                ranges.push((*from, *to));
                after
            }
            [one, after @ ..] => {
                ranges.push((*one, *one));
                after
            }
            [] => return None,
        };
    }
}

fn fits(way: &[Step], name: &[char]) -> bool {
    let (mut step, mut at) = (0, 0);
    // The step behind the last run, and where that run ends for now.
    let mut run: Option<(usize, usize)> = None;
    loop {
        let fit = match (way.get(step), name.get(at)) {
            (None, None) => return true,
            (Some(Step::Run), _) => {
                step += 1;
                run = Some((step, at));
                continue;
            }
            (Some(Step::One), Some(_)) => true,
            (Some(Step::Letter(letter)), Some(here)) => letter == here,
            (Some(Step::Class(ranges, inside)), Some(here)) => {
                ranges.iter().any(|(from, to)| from <= here && here <= to) == *inside
            }
            (None, Some(_)) | (Some(_), None) => false,
        };
        if fit {
            (step, at) = (step + 1, at + 1);
            continue;
        }
        // The run takes one more, if there is one.
        let Some((next, end)) = run.filter(|&(_, end)| end < name.len()) else {
            return false;
        };
        run = Some((next, end + 1));
        (step, at) = (next, end + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matching(pattern: &str) -> Vec<&'static str> {
        let names = [
            "IMG_0001.JPG",
            "img_0002.jpg",
            "IMG_0003.png",
            "holiday.jpeg",
            "notes.txt",
            "a.b.tar.gz",
            "raw",
            "Été.TXT",
            "a[1].md",
        ];
        let pattern = Pattern::new(pattern).unwrap();
        names
            .into_iter()
            .filter(|name| pattern.matches(name))
            .collect()
    }

    #[test]
    fn whole_names_fit_whatever_their_case() {
        assert_eq!(matching("*.jpg"), ["IMG_0001.JPG", "img_0002.jpg"]);
        assert_eq!(matching("*.{png,jpeg}"), ["IMG_0003.png", "holiday.jpeg"]);
        assert_eq!(matching("img_000[13].*"), ["IMG_0001.JPG", "IMG_0003.png"]);
        assert_eq!(matching("img_000[!1-2].*"), ["IMG_0003.png"]);
        assert_eq!(matching("  ?????.txt "), ["notes.txt"]);
        assert_eq!(matching("éTé.*"), ["Été.TXT"]);
        assert_eq!(matching("*.*.*z"), ["a.b.tar.gz"]);
        assert_eq!(matching("raw"), ["raw"]);
        assert_eq!(matching("{a,b}"), [""; 0]);
        assert_eq!(
            matching("a[1*"),
            ["a[1].md"],
            "a bracket that opens no class"
        );
        assert_eq!(matching("a[[]1[]].md"), ["a[1].md"]);
        assert_eq!(matching("*").len(), 9);
        assert_eq!(Pattern::new("   "), None);
    }

    #[test]
    fn groups_spread_and_stay_few() {
        assert_eq!(
            spread("{a,b}{1,2}.{x}"),
            ["a1.{x}", "a2.{x}", "b1.{x}", "b2.{x}"]
        );
        assert_eq!(spread("{a,b"), ["{a,b"]);
        let many = spread(&"{a,b}".repeat(1000));
        assert_eq!(many.len(), MOST);
        assert!(many[0].starts_with("aaaaaa{a,b}"));
    }

    #[test]
    fn a_slash_makes_it_about_paths() {
        let pattern = Pattern::new("src/*.rs").unwrap();
        assert!(pattern.is_path() && !Pattern::new("*.rs").unwrap().is_path());
        assert!(pattern.matches("src/main.rs") && pattern.matches("src/deep/lib.rs"));
        assert!(!pattern.matches("main.rs"));
    }

    #[test]
    fn a_pattern_made_to_be_slow_is_not() {
        let start = std::time::Instant::now();
        let pattern = Pattern::new(&("*a".repeat(200) + "b")).unwrap();
        assert!(!pattern.matches(&"a".repeat(4000)));
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn the_person_is_told_how_many() {
        assert_eq!(told(0, " *.x "), "Nothing here matches *.x");
        assert_eq!(told(1, "*.x"), "1 item matches *.x");
        assert_eq!(told(2, "*.x"), "2 items match *.x");
    }
}
