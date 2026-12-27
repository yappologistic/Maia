//! Matching a few typed letters against names, with the places to light up.
//!
//! The letters must appear in order. Best is the start of the name, then letters side by side,
//! then the starts of words, then anything early in it. Case never matters.

use maia_base::names;

/// Start letters tried in one name. It bounds the work a long, repetitive name costs.
const STARTS: usize = 8;

/// What is searched for, prepared once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needle {
    letters: Vec<char>,
    /// The same as bytes, when all are ASCII: most names are too, and are matched as such.
    ascii: Option<Vec<u8>>,
}

/// Memory for the work on one name after another.
#[derive(Debug, Default)]
pub struct Scratch {
    letters: Vec<char>,
    trial: Vec<u32>,
    best: Vec<u32>,
}

impl Needle {
    /// `typed` without its spaces, in lower case.
    pub fn new(typed: &str) -> Self {
        let letters: Vec<char> = names::text(typed.as_bytes())
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let ascii = letters
            .iter()
            .map(|&c| u8::try_from(c).ok().filter(u8::is_ascii))
            .collect();
        Self { letters, ascii }
    }

    /// Whether nothing is searched for, which everything matches.
    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// How well `name` fits, or `None` when it does not.
    pub fn score(&self, name: &[u8], scratch: &mut Scratch) -> Option<i32> {
        if self.is_empty() {
            return Some(0);
        }
        if name.is_ascii() {
            let ascii = self.ascii.as_deref()?;
            if !in_order(ascii, name) {
                return None;
            }
            return search(ascii, &Bytes(name), &mut scratch.trial, &mut scratch.best);
        }
        scratch.letters.clear();
        scratch.letters.extend(names::text(name).chars());
        search(
            &self.letters,
            &Letters(&scratch.letters),
            &mut scratch.trial,
            &mut scratch.best,
        )
    }

    /// How well `name` fits and which of its letters do, counted in `char`s.
    pub fn places(&self, name: &str) -> Option<(i32, Vec<usize>)> {
        let letters: Vec<char> = name.chars().collect();
        if self.is_empty() {
            return Some((0, Vec::new()));
        }
        let (mut trial, mut best) = (Vec::new(), Vec::new());
        let score = search(&self.letters, &Letters(&letters), &mut trial, &mut best)?;
        Some((score, best.into_iter().map(|at| at as usize).collect()))
    }
}

/// What is typed for something that has a name and a path: each of its words is in the name, or
/// stands as it is in the path. Letters that are merely in order there would
/// be in almost any long path.
#[derive(Clone, Debug, Default)]
pub struct Words(Vec<(Needle, String)>);

impl Words {
    /// The words of `typed`.
    pub fn new(typed: &str) -> Self {
        let words = typed.split_whitespace();
        Self(
            words
                .map(|word| (Needle::new(word), word.to_lowercase()))
                .collect(),
        )
    }

    /// How well what is called `name` and is at `path` fits, or `None` when it does not. A name counts for more.
    pub fn score(&self, name: &str, path: &str, scratch: &mut Scratch) -> Option<i32> {
        let path = names::text(path.as_bytes()).to_lowercase();
        self.0
            .iter()
            .map(|(needle, word)| {
                let score = needle.score(name.as_bytes(), scratch);
                score
                    .map(|score| score + NAMED)
                    .or_else(|| path.contains(word).then_some(0))
            })
            .sum()
    }
}

/// Tells in one pass over a name whether it fits and how well it can at most, for a search
/// through many that shows only the best: most need no score then.
#[derive(Clone, Debug)]
pub struct Gauge {
    /// For every byte, the places of the needle that have this letter.
    places: Box<[u64; 256]>,
    letters: u32,
}

impl Gauge {
    /// `None` when letters are looked for that need the long way: some outside ASCII, none at
    /// all, or more than a word of the machine has bits.
    pub fn new(needle: &Needle) -> Option<Self> {
        let ascii = needle.ascii.as_deref()?;
        if ascii.is_empty() || ascii.len() > 64 {
            return None;
        }
        let mut places = Box::new([0; 256]);
        for (at, letter) in ascii.iter().enumerate() {
            for letter in [letter.to_ascii_lowercase(), letter.to_ascii_uppercase()] {
                if let Some(places) = places.get_mut(usize::from(letter)) {
                    *places |= 1 << at;
                }
            }
        }
        Some(Self {
            places,
            letters: ascii.len() as u32,
        })
    }

    /// No less than what [`Needle::score`] gives; `None` when the name does not fit. The name
    /// must be ASCII.
    pub fn at_most(&self, name: &[u8]) -> Option<i32> {
        // One bit for each letter looked for: found after all before it, found next to the one
        // before it, found where a word begins.
        let (mut found, mut beside, mut words) = (0_u64, 0_u64, 0_u64);
        let (mut last, mut before) = (0_u64, 0_u8);
        for &letter in name {
            let here = self.places.get(usize::from(letter)).copied().unwrap_or(0);
            // Most letters of most names are none of those looked for.
            if here != 0 {
                found |= (found << 1 | 1) & here;
                beside |= last << 1 & here;
                let begins = parts_words(before.into())
                    || before.is_ascii_lowercase() && letter.is_ascii_uppercase();
                words |= if begins { here } else { 0 };
            }
            (last, before) = (here, letter);
        }
        if found >> (self.letters - 1) & 1 == 0 {
            return None;
        }
        let is_first = name
            .first()
            .and_then(|&letter| self.places.get(usize::from(letter)))
            .is_some_and(|here| here & 1 == 1);
        let first = if is_first {
            FIRST
        } else {
            (words & 1) as i32 * WORD - 1
        };
        let rest = u64::MAX.checked_shr(64 - self.letters).unwrap_or(0) & !1;
        let count = |places: u64| (places & rest).count_ones() as i32;
        let next = count(beside) * BESIDE - 2 * count(!beside);
        Some(first + next + count(words) * WORD - shortness(name.len()))
    }
}

/// Whether the letters are in `name` in order: the quick no that most names get.
fn in_order(needle: &[u8], name: &[u8]) -> bool {
    let mut left = needle.iter();
    let Some(mut next) = left.next() else {
        return true;
    };
    for letter in name {
        if letter.to_ascii_lowercase() == *next {
            match left.next() {
                Some(letter) => next = letter,
                None => return true,
            }
        }
    }
    false
}

/// A name as the search reads it.
trait Name {
    type Letter: Copy + PartialEq;
    fn length(&self) -> usize;
    /// The letter in lower case.
    fn lower(&self, at: usize) -> Option<Self::Letter>;
    /// Whether a word begins there.
    fn begins_word(&self, at: usize) -> bool;
}

struct Bytes<'a>(&'a [u8]);

impl Name for Bytes<'_> {
    type Letter = u8;

    fn length(&self) -> usize {
        self.0.len()
    }

    fn lower(&self, at: usize) -> Option<u8> {
        self.0.get(at).map(u8::to_ascii_lowercase)
    }

    fn begins_word(&self, at: usize) -> bool {
        let before = at.checked_sub(1).and_then(|before| self.0.get(before));
        before
            .zip(self.0.get(at))
            .is_some_and(|(&before, &letter)| {
                parts_words(before.into())
                    || before.is_ascii_lowercase() && letter.is_ascii_uppercase()
            })
    }
}

struct Letters<'a>(&'a [char]);

impl Name for Letters<'_> {
    type Letter = char;

    fn length(&self) -> usize {
        self.0.len()
    }

    fn lower(&self, at: usize) -> Option<char> {
        // A letter that becomes several in lower case counts as the first of them.
        self.0
            .get(at)
            .and_then(|letter| letter.to_lowercase().next())
    }

    fn begins_word(&self, at: usize) -> bool {
        let before = at.checked_sub(1).and_then(|before| self.0.get(before));
        before.zip(self.0.get(at)).is_some_and(|(&before, letter)| {
            parts_words(before) || before.is_lowercase() && letter.is_uppercase()
        })
    }
}

fn parts_words(letter: char) -> bool {
    matches!(letter, ' ' | '_' | '-' | '.' | '/' | '\\' | '(' | '[')
}

/// The best of the matches that begin at the first few places; its places are left in `best`.
fn search<N: Name>(
    needle: &[N::Letter],
    name: &N,
    trial: &mut Vec<u32>,
    best: &mut Vec<u32>,
) -> Option<i32> {
    let (&first, rest) = needle.split_first()?;
    let mut best_score = None;
    let starts = (0..name.length())
        .filter(|&at| name.lower(at) == Some(first))
        .take(STARTS);
    for start in starts {
        trial.clear();
        trial.push(start as u32);
        if !follow(rest, name, start + 1, trial) {
            // What does not fit from here fits from no later place either.
            break;
        }
        let score = rate(name, trial);
        if best_score.is_none_or(|best| score > best) {
            best_score = Some(score);
            best.clone_from(trial);
        }
    }
    best_score
}

/// Finds each letter in turn: next to the last one, else where a word begins, else the nearest.
fn follow<N: Name>(rest: &[N::Letter], name: &N, mut from: usize, places: &mut Vec<u32>) -> bool {
    for &letter in rest {
        let here = |at: &usize| name.lower(*at) == Some(letter);
        let found = if here(&from) {
            Some(from)
        } else {
            let mut all = (from..name.length()).filter(here);
            let nearest = all.next();
            nearest
                .filter(|&at| name.begins_word(at))
                .or_else(|| {
                    all.find(|&at| name.begins_word(at)).filter(|&at| {
                        // Not so far that the letters after it no longer fit.
                        fits(rest_after(rest, places.len()), name, at + 1)
                    })
                })
                .or(nearest)
        };
        let Some(at) = found else { return false };
        places.push(at as u32);
        from = at + 1;
    }
    true
}

/// The letters after the one being placed, when `placed` are, the first letter included.
fn rest_after<L>(rest: &[L], placed: usize) -> &[L] {
    rest.get(placed..).unwrap_or_default()
}

fn fits<N: Name>(letters: &[N::Letter], name: &N, from: usize) -> bool {
    let mut at = from;
    letters.iter().all(|&letter| {
        while at < name.length() {
            at += 1;
            if name.lower(at - 1) == Some(letter) {
                return true;
            }
        }
        false
    })
}

/// What a match at the very start is worth.
const FIRST: i32 = 60;
/// For a word that is in the name and not only above it.
const NAMED: i32 = 1000;
/// What a letter right after the one before it is worth.
const BESIDE: i32 = 25;
/// What a letter that begins a word is worth.
const WORD: i32 = 18;

/// What is taken off for the length of a name: a short one is hit more exactly.
fn shortness(length: usize) -> i32 {
    (length as i32 / 8).min(10)
}

fn rate<N: Name>(name: &N, places: &[u32]) -> i32 {
    let mut score = 0;
    let mut last: Option<i32> = None;
    for &place in places {
        let at = place as i32;
        match last {
            None => score += if at == 0 { FIRST } else { -at.min(30) },
            Some(last) if at == last + 1 => score += BESIDE,
            Some(last) => score -= (at - last).min(20),
        }
        if name.begins_word(place as usize) {
            score += WORD;
        }
        last = Some(at);
    }
    score - shortness(name.length())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(typed: &str, name: &str) -> Option<i32> {
        Needle::new(typed).score(name.as_bytes(), &mut Scratch::default())
    }

    #[test]
    fn a_long_path_does_not_fit_what_only_has_its_letters() {
        let score =
            |typed: &str, name, path| Words::new(typed).score(name, path, &mut Scratch::default());
        let far = "/private/var/folders/moon/stage/two";
        assert_eq!(score("one", "Home", far), None);
        assert_eq!(score("Moon", "Home", far), Some(0));
        assert!(score("hm stage", "Home", far) > score("stage", "Home", far));
        assert_eq!(score("stage/two", "Home", far), Some(0));
        assert_eq!(score("home sun", "Home", far), None);
        assert_eq!(score(" ", "Home", far), Some(0));
    }

    #[test]
    fn a_letter_in_pieces_is_found_as_the_one_it_is_where_the_system_has_such() {
        let (pieces, whole) = ("U\u{308}ber.txt", "\u{dc}ber.txt");
        let needle = Needle::new("\u{fc}ber");
        let score = |name: &str| needle.score(name.as_bytes(), &mut Scratch::default());
        let is_one = names::text(pieces.as_bytes()) == whole;
        assert_eq!(score(pieces).is_some(), is_one);
        assert_eq!(score(pieces) == score(whole), is_one);
        let words = Words::new("\u{fc}ber");
        let found = words.score("Home", pieces, &mut Scratch::default());
        assert_eq!(found.is_some(), is_one);
    }

    #[test]
    fn a_gauge_never_says_too_little() {
        let mut seed = 1_u32;
        let mut text = |letters: &[u8], most: u32| -> String {
            let mut next = |below: u32| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) % below
            };
            let length = next(most + 1);
            (0..length)
                .map(|_| char::from(letters[next(letters.len() as u32) as usize]))
                .collect()
        };
        let (mut fit, mut exact) = (0, 0);
        for _ in 0..20_000 {
            let (typed, name) = (text(b"abAB-", 6), text(b"abcABC-/_", 24));
            let score = score(&typed, &name);
            let Some(gauge) = Gauge::new(&Needle::new(&typed)) else {
                assert_eq!(typed, "");
                continue;
            };
            let most = gauge.at_most(name.as_bytes());
            assert_eq!(most.is_some(), score.is_some(), "{typed} {name}");
            assert!(most >= score, "{typed} {name}: {most:?} {score:?}");
            fit += usize::from(most.is_some());
            exact += usize::from(most.is_some() && most == score);
        }
        assert!(exact * 8 > fit, "it says too much: {exact} of {fit}");
        assert!(Gauge::new(&Needle::new("é")).is_none());
        assert!(Gauge::new(&Needle::new(&"a".repeat(65))).is_none());
        let long = "a".repeat(64);
        let gauge = Gauge::new(&Needle::new(&long)).unwrap();
        assert_eq!(gauge.at_most(long.as_bytes()), score(&long, &long));
    }

    /// Names in the order they fit, best first.
    fn ranked<'a>(typed: &str, names: &[&'a str]) -> Vec<&'a str> {
        let mut fits: Vec<_> = names
            .iter()
            .filter_map(|n| Some((score(typed, n)?, *n)))
            .collect();
        fits.sort_by_key(|(score, _)| -score);
        fits.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn the_better_fit_comes_first() {
        assert_eq!(
            ranked(
                "main",
                &["domain", "main.rs", "my-main", "makeitnew", "mind"]
            ),
            ["main.rs", "my-main", "makeitnew", "domain"]
        );
        assert_eq!(ranked("fb", &["foobar", "fooBar"]), ["fooBar", "foobar"]);
        assert_eq!(ranked("", &["b", "a"]), ["b", "a"]);
    }

    #[test]
    fn case_and_spaces_do_not_matter_in_any_script() {
        assert!(score("Read Me", "README.md").is_some());
        assert!(score("éa", "ÉTÉ à l").is_none());
        assert!(score("éa", "ÉTÉ à la").is_some());
        assert!(score("سل", "سلام.txt").is_some());
        assert!(score("abc", "acb").is_none());
        assert!(score("é", "e").is_none());
    }

    #[test]
    fn a_word_start_too_far_does_not_lose_the_match() {
        // The second `a` begins a word, but no `b` follows it.
        assert!(score("xab", "xzab-a").is_some());
        assert!(score("xab", "xzab-a").is_some());
        assert_eq!(Needle::new("xab").places("xzab-a").unwrap().1, [0, 2, 3]);
    }

    #[test]
    fn places_are_letters_not_bytes() {
        assert_eq!(Needle::new("ab").places("éa_b").unwrap().1, [1, 3]);
        assert_eq!(Needle::new("ab").places("nothing"), None);
    }

    #[test]
    fn ascii_and_other_names_are_rated_alike() {
        for name in ["one two", "OneTwo", "x_one-two.txt"] {
            let letters: Vec<char> = name.chars().collect();
            let needle = Needle::new("ot");
            let slow = search(
                &needle.letters,
                &Letters(&letters),
                &mut vec![],
                &mut vec![],
            );
            assert_eq!(needle.score(name.as_bytes(), &mut Scratch::default()), slow);
        }
    }

    /// A name that counts how often one of its letters is read.
    struct Counted<'a>(Bytes<'a>, std::cell::Cell<usize>);

    impl Name for Counted<'_> {
        type Letter = u8;

        fn length(&self) -> usize {
            self.0.length()
        }

        fn lower(&self, at: usize) -> Option<u8> {
            self.1.set(self.1.get() + 1);
            self.0.lower(at)
        }

        fn begins_word(&self, at: usize) -> bool {
            self.0.begins_word(at)
        }
    }

    #[test]
    fn a_long_name_costs_little() {
        let letters = "a".repeat(100_000);
        for (needle, fits) in [("a".repeat(50), true), ("aab".to_owned(), false)] {
            let name = Counted(Bytes(letters.as_bytes()), std::cell::Cell::default());
            let found = search(needle.as_bytes(), &name, &mut vec![], &mut vec![]);
            assert_eq!(found.is_some(), fits);
            let read = name.1.get();
            assert!(read < 2 * letters.len(), "{read} letters were read");
            assert_eq!(score(&needle, &letters).is_some(), fits);
        }
    }
}
