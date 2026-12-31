//! How well what is typed fits the name of a command, a setting, a theme or a line of a menu.
//!
//! These are names of a few words that people half remember, so whole words and the starts of
//! words count, in this order; letters scattered through a name do not.

use std::collections::HashSet;

/// Letters looked at of what is typed. More fit no name.
const LONGEST: usize = 64;

/// What is typed, prepared once for many names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    text: Vec<char>,
    words: Vec<Vec<char>>,
}

/// How well something fits. More is better.
pub type Rank = i32;

const SAME: Rank = 4000;
const BEGINS: Rank = 3000;
const WORDS: Rank = 2500;
const INSIDE: Rank = 2000;
const STARTS: Rank = 1000;
const BESIDE: Rank = 500;

impl Typed {
    /// `typed`, without regard to case and to spaces around it.
    pub fn new(typed: &str) -> Self {
        let short: String = typed.chars().take(LONGEST).collect();
        let words: Vec<Vec<char>> = short.split_whitespace().map(lower).collect();
        Self {
            text: words.join(&' '),
            words,
        }
    }

    /// Whether nothing is typed, which everything fits.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// How well it fits `name`.
    pub fn rank(&self, name: &str) -> Option<Rank> {
        self.rank_with(name, "")
    }

    /// How well it fits `name`, which can be found by the words of `also` too: a category, a
    /// sentence about it.
    pub fn rank_with(&self, name: &str, also: &str) -> Option<Rank> {
        if self.is_empty() {
            return Some(0);
        }
        let name = lower(name);
        // Among names that fit alike the shorter one is meant.
        let length = Rank::try_from(name.len().min(400)).unwrap_or(400) / 4;
        let rank = if name == self.text {
            SAME
        } else if name.starts_with(&self.text) {
            BEGINS
        } else if self.words.iter().all(|word| begins(&name, word).is_some()) {
            WORDS
        } else if find(&name, &self.text).is_some() {
            INSIDE
        } else if self.starts(&name).is_some() {
            STARTS
        } else {
            let also = lower(also);
            let fits =
                |word: &Vec<char>| begins(&name, word).is_some() || begins(&also, word).is_some();
            // Their own names say nothing of how well these fit, so they keep their order: first
            // those with the whole word.
            let is_whole = |word: &Vec<char>| {
                let after = begins(&also, word).and_then(|at| also.get(at + word.len()));
                after.is_none_or(|next| !next.is_alphanumeric())
            };
            let is_named = self.words.iter().all(is_whole);
            return (self.words.iter().all(fits)).then_some(BESIDE + Rank::from(is_named));
        };
        Some(rank - length)
    }

    /// Which letters of `name` it is about, counted in `char`s, in order. Words that are found
    /// elsewhere than in the name have none.
    pub fn places(&self, name: &str) -> Vec<usize> {
        if self.is_empty() {
            return Vec::new();
        }
        let name = lower(name);
        if name.starts_with(&self.text) {
            return (0..self.text.len()).collect();
        }
        let runs = self.words.iter().map(|word| {
            let at = begins(&name, word)?;
            Some(at..at + word.len())
        });
        let runs: Vec<_> = runs.collect();
        let all = runs.iter().all(Option::is_some);
        let whole = || find(&name, &self.text).map(|at| (at..at + self.text.len()).collect());
        let other = (!all).then(|| whole().or_else(|| self.starts(&name)));
        let words = || runs.into_iter().flatten().flatten().collect();
        let mut places: Vec<usize> = other.flatten().unwrap_or_else(words);
        places.sort_unstable();
        places.dedup();
        places
    }

    /// The letters of `name` that it is made of when it is the starts of its words run together,
    /// as in "tohi" for "Toggle Hidden Files".
    fn starts(&self, name: &[char]) -> Option<Vec<usize>> {
        let [typed] = self.words.as_slice() else {
            return None;
        };
        if typed.len() < 2 {
            return None;
        }
        let mut starts = Starts {
            name,
            typed,
            dead: HashSet::new(),
            places: Vec::with_capacity(typed.len()),
        };
        starts.take(0, 0).then_some(starts.places)
    }
}

/// Finds what is typed in the starts of the words of a name. The first word that is taken gives as
/// many letters as it can, then fewer until the rest fits.
struct Starts<'a> {
    name: &'a [char],
    typed: &'a [char],
    /// Places in the name and in what is typed from which nothing fits: each is tried once, so
    /// that a name of many like words takes no longer than any other.
    dead: HashSet<(usize, usize)>,
    places: Vec<usize>,
}

impl Starts<'_> {
    fn take(&mut self, from: usize, done: usize) -> bool {
        if done == self.typed.len() {
            return true;
        }
        if self.dead.contains(&(from, done)) {
            return false;
        }
        let typed = self.typed.get(done..).unwrap_or_default();
        for start in (from..self.name.len()).filter(|at| is_start(self.name, *at)) {
            let rest = self.name.get(start..).unwrap_or_default();
            let same = rest.iter().zip(typed).take_while(|(a, b)| a == b).count();
            for taken in (1..=same).rev() {
                let had = self.places.len();
                self.places.extend(start..start + taken);
                if self.take(start + taken, done + taken) {
                    return true;
                }
                self.places.truncate(had);
            }
        }
        self.dead.insert((from, done));
        false
    }
}

fn lower(text: &str) -> Vec<char> {
    // One letter for each, so that places in it are places in the name.
    let one = |letter: char| letter.to_lowercase().next().unwrap_or(letter);
    text.chars().map(one).collect()
}

fn is_start(name: &[char], at: usize) -> bool {
    let here = name.get(at).is_some_and(|letter| letter.is_alphanumeric());
    let before = at.checked_sub(1).and_then(|before| name.get(before));
    here && before.is_none_or(|letter| !letter.is_alphanumeric())
}

/// Where a word of `name` begins with `word`.
fn begins(name: &[char], word: &[char]) -> Option<usize> {
    (0..name.len()).find(|at| {
        (is_start(name, *at) || *at == 0 || word.first().is_some_and(|c| !c.is_alphanumeric()))
            && name.get(*at..).is_some_and(|rest| rest.starts_with(word))
    })
}

fn find(name: &[char], text: &[char]) -> Option<usize> {
    name.windows(text.len().max(1))
        .position(|part| part == text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best<'a>(typed: &str, names: &[&'a str]) -> Vec<&'a str> {
        let typed = Typed::new(typed);
        let ranked = names
            .iter()
            .filter_map(|name| Some((typed.rank(name)?, *name)));
        let mut ranked: Vec<_> = ranked.collect();
        ranked.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        ranked.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn what_begins_with_it_comes_before_what_only_has_it() {
        let names = ["Close Tab", "Tab", "Tab Search", "Stable", "New Folder"];
        assert_eq!(
            best("tab", &names),
            ["Tab", "Tab Search", "Close Tab", "Stable"]
        );
    }

    #[test]
    fn words_fit_in_any_order_and_starts_of_words_run_together() {
        let names = ["Toggle Hidden Files", "Go to Home", "Total"];
        assert_eq!(best("files hid", &names), ["Toggle Hidden Files"]);
        assert_eq!(best("tohi", &names), ["Toggle Hidden Files"]);
        assert_eq!(best("goho", &names), ["Go to Home"]);
        // Scattered letters are not enough.
        assert_eq!(best("tgf", &names), [""; 0]);
        assert_eq!(best("oal", &names), [""; 0]);
    }

    #[test]
    fn other_words_about_it_count_least() {
        let typed = Typed::new("zip");
        assert!(typed.rank("7-Zip") > typed.rank_with("Compress", "make a zip"));
        assert!(typed.rank_with("Compress", "make a zip").is_some());
        assert_eq!(typed.rank("Compress"), None);
        assert_eq!(
            Typed::new("compress zip").rank_with("Zip", "Compress"),
            Some(BESIDE + 1)
        );
        let typed = Typed::new("commit");
        let [one, many] = ["Stage and commit them", "The commits of a branch"];
        assert!(typed.rank_with("Changes", one) > typed.rank_with("History", many));
    }

    #[test]
    fn the_letters_found_are_those_of_the_match() {
        let places = |typed: &str, name: &str| Typed::new(typed).places(name);
        assert_eq!(places("tab", "Close Tab"), [6, 7, 8]);
        assert_eq!(places("tohi", "Toggle Hidden"), [0, 1, 7, 8]);
        assert_eq!(places("ble", "Stable"), [3, 4, 5]);
        assert_eq!(places("x", "Close Tab"), [] as [usize; 0]);
        assert_eq!(places("ört", "Der Örtliche"), [4, 5, 6]);
    }

    #[test]
    fn anything_can_be_typed() {
        for typed in ["", "   ", "\u{202e}", "🦀", "a\0b", &"x".repeat(10_000)] {
            let typed = Typed::new(typed);
            typed.rank_with("Name 🦀", "");
            typed.places("Name 🦀 \u{1F1E6}");
        }
        // Many like words must not take forever.
        let like = Typed::new(&format!("{}b", "a".repeat(40)));
        assert_eq!(like.rank(&"a ".repeat(120)), None);
        assert_eq!(Typed::new("  ").rank("anything"), Some(0));
    }
}
