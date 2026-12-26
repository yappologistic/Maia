//! What the person chose for previews while Maia runs, the same in every panel.

use maia_config::settings::InspectorLayout;

use crate::notches::Notches;

/// The smallest and the largest a preview may be, as a share of the panel.
const SHARES: [f32; 2] = [0.15, 0.85];
/// How much of the panel a preview takes at first.
pub const USUAL: f32 = 0.42;
/// How far the text of previews is made smaller or larger, in points.
const STEPS: [i32; 2] = [-6, 16];

/// The choices.
#[derive(Clone, Debug)]
pub struct Options {
    /// Whether lines of text are numbered.
    pub numbers: bool,
    /// Whether long lines of code go on below.
    wraps_code: bool,
    /// The same for what is written to be read.
    wraps_prose: bool,
    /// Whether it is said who wrote each line.
    pub blame: bool,
    /// Whether logs show what is written to them.
    pub follows: bool,
    /// Whether a zoomed picture shows where one is in it.
    pub minimap: bool,
    /// Whether all facts about a file are there, and not only those one looks for.
    pub all_facts: bool,
    /// Where the inspector is, when not as the settings say.
    pub place: Option<InspectorLayout>,
    /// How much of the panel it takes.
    share: f32,
    /// Points that text is larger than the settings say.
    step: i32,
    /// Turns of the wheel over a preview with Ctrl held.
    pub notches: Notches,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            numbers: true,
            wraps_code: false,
            wraps_prose: true,
            blame: false,
            follows: true,
            minimap: true,
            all_facts: false,
            place: None,
            share: USUAL,
            step: 0,
            notches: Notches::default(),
        }
    }
}

impl Options {
    /// Whether long lines go on below, of what is written to be read or of code.
    pub fn wraps(&self, is_prose: bool) -> bool {
        if is_prose {
            self.wraps_prose
        } else {
            self.wraps_code
        }
    }

    /// Turns that on or off.
    pub fn turn_wrap(&mut self, is_prose: bool) {
        let wraps = if is_prose {
            &mut self.wraps_prose
        } else {
            &mut self.wraps_code
        };
        *wraps = !*wraps;
    }

    /// How much of the panel the inspector takes.
    pub fn share(&self) -> f32 {
        self.share
    }

    /// Gives it another share, as far as the list and it both keep some room.
    pub fn set_share(&mut self, share: f32) {
        self.share = share.clamp(SHARES[0], SHARES[1]);
    }

    /// Points that text is larger than the settings say.
    pub fn step(&self) -> i32 {
        self.step
    }

    /// Makes the text of previews larger or smaller; `None` is as the settings say again.
    pub fn enlarge(&mut self, by: Option<i32>) {
        self.step = by.map_or(0, |by| (self.step + by).clamp(STEPS[0], STEPS[1]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_keep_some_room_and_text_a_size_one_can_read() {
        let mut options = Options::default();
        options.set_share(0.01);
        assert_eq!(options.share(), 0.15);
        options.set_share(7.0);
        assert_eq!(options.share(), 0.85);
        for _ in 0..30 {
            options.enlarge(Some(1));
        }
        assert_eq!(options.step(), 16);
        options.enlarge(None);
        options.enlarge(Some(-9));
        assert_eq!(options.step(), -6);
    }
}
