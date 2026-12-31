//! Tests of what must hold for every input: many made-up ones, and the number that brings one back.

use std::env;

/// Runs `check` with `count` different [`Dice`]. When one of them fails, the number that makes the
/// same one again is printed: `MAIA_CASE=number` runs that one alone.
///
/// The same cases are taken each time, so that a test does not fail on one day and pass on the
/// next. `MAIA_CASES=100` takes a hundred times as many, for a search that may last.
pub fn cases(count: u64, check: impl Fn(&mut Dice)) {
    let number = |name| {
        env::var(name)
            .ok()
            .and_then(|text: String| text.parse().ok())
    };
    if let Some(only) = number("MAIA_CASE") {
        check(&mut Dice::new(only));
        return;
    }
    for case in 0..count.saturating_mul(number("MAIA_CASES").unwrap_or(1)) {
        let named = Named(case);
        check(&mut Dice::new(case));
        drop(named);
    }
}

/// Says which case it was when a test ends in the middle of it.
struct Named(u64);

impl Drop for Named {
    #[expect(
        clippy::print_stderr,
        reason = "whoever reads the failure needs the number"
    )]
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("this was case {0}: MAIA_CASE={0} runs it alone", self.0);
        }
    }
}

/// Makes things up, and the same ones for the same number.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    /// Those of one case.
    pub fn new(case: u64) -> Self {
        Self(case.wrapping_mul(0xA076_1D64_78BD_642F) ^ 0xE703_7ED1_A0B4_28DB)
    }

    /// Any number at all. (This is `SplitMix64`, by Sebastiano Vigna, which is in the public domain.)
    pub fn any(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// A number below `end`, and 0 when that is 0.
    pub fn below(&mut self, end: usize) -> usize {
        let end = u64::try_from(end).unwrap_or(u64::MAX).max(1);
        usize::try_from(self.any() % end).unwrap_or(0)
    }

    /// True once in `times`.
    pub fn once_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    /// One of `these`, of which there has to be one.
    pub fn one_of<'a, T>(&mut self, these: &'a [T]) -> &'a T {
        let at = self.below(these.len());
        these.get(at).expect("something to choose from")
    }

    /// Up to `most` things that `make` makes.
    pub fn several<T>(&mut self, most: usize, mut make: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let count = self.below(most.saturating_add(1));
        (0..count).map(|_| make(self)).collect()
    }

    /// Up to `most` bytes, of any kind.
    pub fn bytes(&mut self, most: usize) -> Vec<u8> {
        self.several(most, |dice| dice.any().to_le_bytes()[0])
    }

    /// Text of up to `most` characters, with those that programs trip over: other writing systems,
    /// letters made of parts, signs that turn the direction, quotes, slashes and line breaks.
    pub fn text(&mut self, most: usize) -> String {
        const ODD: [char; 30] = [
            ' ', '.', '-', '_', '/', '\\', '\'', '"', '`', '$', '%', '&', '*', '?', '[', ']', ':',
            '~', '\n', '\t', 'ß', 'İ', 'é', '\u{301}', '\u{202e}', '\u{200d}', '漢', 'ص', '👩',
            '🏽',
        ];
        let made = self.several(most, |dice| match dice.below(3) {
            0 => *dice.one_of(&ODD),
            _ => char::from(b'a' + u8::try_from(dice.below(26)).unwrap_or(0)),
        });
        made.into_iter().collect()
    }

    /// A name that every system takes for a file: not empty, no signs that Windows refuses, and not
    /// one of the names it keeps for devices.
    pub fn name(&mut self) -> String {
        let refused = |sign: char| sign.is_control() || "/\\:*?\"<>|".contains(sign);
        let text: String = self
            .text(12)
            .chars()
            .filter(|sign| !refused(*sign))
            .collect();
        format!("n{}", text.trim_end_matches(['.', ' ']))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_is_the_same_each_time_and_unlike_the_others() {
        let made = |case| Dice::new(case).bytes(64);
        assert_eq!(made(7), made(7));
        let all: std::collections::HashSet<_> =
            (0..200).map(|case| Dice::new(case).any()).collect();
        assert_eq!(all.len(), 200);
    }

    #[test]
    fn what_is_made_up_keeps_to_its_bounds() {
        cases(500, |dice| {
            assert!(dice.below(5) < 5);
            assert_eq!(dice.below(0), 0);
            assert!(dice.text(9).chars().count() <= 9);
            let name = dice.name();
            assert!(
                !name.contains(['/', '\\', '\n']) && !name.ends_with(['.', ' ']),
                "{name:?}"
            );
        });
    }
}
