//! The signs of prompts: the shapes that lead from one ground to the next, and the small pictures
//! of branches, folders and systems. Themes for shells print them as characters that belong to
//! nobody, so no usual font has them. The shapes are drawn here, as large as a cell, so that they
//! close with the grounds beside them. The pictures come from a font made for them, when the
//! person has one: that is looked for the first time something prints one.

use std::f32::consts::FRAC_PI_2;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_term::View;
use rune::{Color, Family, Shape, text};

use crate::app::App;

/// Pieces that a half circle is drawn with.
const PIECES: usize = 24;
/// How thick a line is, for each point of the width of a cell.
const LINE: f32 = 0.14;
/// Points that a shape reaches over the ground it comes out of, so that none is seen between them.
const OVER: f32 = 1.0;

/// Signs of every edition of the fonts made for prompts: a branch, a folder, a house, a bolt.
const KNOWN: [char; 4] = ['\u{e0a0}', '\u{f07b}', '\u{f015}', '\u{f0e7}'];

/// Whether `letter` is one that everybody may use for something else, as those fonts do.
fn is_private(letter: char) -> bool {
    matches!(letter, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}')
}

/// Whether `letter` is a sign that a font has to have.
pub(super) fn needs_font(letter: char) -> bool {
    is_private(letter) && !matches!(letter, '\u{e0b0}'..='\u{e0bf}')
}

/// The shape of `letter` in a cell of this size, for one that leads from one ground to the next.
pub(super) fn shape(letter: char, [wide, high]: [f32; 2], ink: Color) -> Option<Shape> {
    let number = u32::from(letter)
        .checked_sub(0xe0b0)
        .filter(|it| *it < 16)?;
    let (right, left) = (wide + OVER, -OVER);
    let middle = high / 2.0;
    // Those that come out of the ground at their right are the others seen in a mirror.
    let faces_left = matches!(number, 2 | 3 | 6 | 7);
    let seen = |points: Vec<[f32; 2]>| -> Vec<[f32; 2]> {
        if faces_left {
            points.into_iter().map(|[x, y]| [wide - x, y]).collect()
        } else {
            points
        }
    };
    let round = || {
        (0..=PIECES).map(|at| {
            let turn = (at as f32 / PIECES as f32 * 2.0 - 1.0) * FRAC_PI_2;
            [wide * turn.cos(), middle + middle * turn.sin()]
        })
    };
    let line = wide * LINE;
    let outline = match number {
        0 | 2 => vec![
            [left, 0.0],
            [0.0, 0.0],
            [wide, middle],
            [0.0, high],
            [left, high],
        ],
        4 | 6 => [[left, 0.0]]
            .into_iter()
            .chain(round())
            .chain([[left, high]])
            .collect(),
        8 => vec![[left, 0.0], [0.0, 0.0], [wide, high], [left, high]],
        10 => vec![[right, 0.0], [right, high], [0.0, high], [wide, 0.0]],
        12 => vec![[left, 0.0], [wide, 0.0], [0.0, high], [left, high]],
        14 => vec![[0.0, 0.0], [right, 0.0], [right, high], [wide, high]],
        1 | 3 => {
            let points = seen(vec![[0.0, 0.0], [wide - line, middle], [0.0, high]]);
            return Some(Shape::new().stroke(points, line, ink));
        }
        5 | 7 => {
            let narrow = (wide - line / 2.0) / wide;
            let points = round().map(|[x, y]| [x * narrow, y]).collect();
            return Some(Shape::new().stroke(seen(points), line, ink));
        }
        9 | 15 => return Some(Shape::new().stroke([[0.0, 0.0], [wide, high]], line, ink)),
        _ => return Some(Shape::new().stroke([[0.0, high], [wide, 0.0]], line, ink)),
    };
    Some(Shape::new().fill(seen(outline), ink))
}

/// The font that has the pictures.
#[derive(Default)]
pub(super) struct Signs {
    /// The one there is.
    pub family: Option<Family>,
    /// The font of code it was looked for with, once it was.
    asked: Option<String>,
    coming: Option<Receiver<Option<String>>>,
}

/// How well a font called `name` goes into cells, the best first. `None` for one that is not made
/// for prompts as far as its name says.
fn rank(name: &str) -> Option<u8> {
    let name = name.to_lowercase();
    let has = |word: &str| name.split([' ', '-']).any(|it| it == word);
    if name.contains("symbols nerd font mono") {
        Some(0)
    } else if name.contains("nerd font mono") || has("nfm") {
        // Its pictures are as wide as a letter.
        Some(1)
    } else if name.contains("nerd font propo") || has("nfp") {
        Some(3)
    } else if name.contains("nerd font") || has("nf") {
        Some(2)
    } else {
        None
    }
}

/// The font to take pictures from: `own` when it has them, else the best that is installed. Reads
/// fonts, which takes a while.
fn find(own: &str) -> Option<String> {
    let has_them = |name: &str| text::family_coverage(name, &KNOWN) == Some(KNOWN.len());
    if !own.is_empty() && has_them(own) {
        return Some(own.to_owned());
    }
    let mut made: Vec<(u8, &str)> = text::installed_families()
        .iter()
        .filter_map(|it| Some((rank(it.name())?, it.name())))
        .collect();
    made.sort_unstable();
    let best = made.into_iter().find(|(_, name)| has_them(name));
    best.map(|(_, name)| name.to_owned())
}

/// Whether a picture is on screen.
fn is_wanted(view: &View) -> bool {
    let mut pinned = view.lines.iter().flat_map(|line| &line.pinned);
    pinned.any(|own| needs_font(own.character))
}

impl App {
    /// Looks for a font with the pictures of prompts once one is on screen, and again when there
    /// is another font of code. Whether the rows look different now.
    pub(super) fn poll_prompt_signs(&mut self) -> bool {
        let signs = &mut self.terminal.signs;
        if let Some(coming) = &signs.coming {
            let found = match coming.try_recv() {
                Ok(found) => found,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => None,
            };
            let family = found.and_then(|name| Family::try_intern(name.as_str()));
            signs.coming = None;
            return std::mem::replace(&mut signs.family, family) != family;
        }
        let own = self.settings.inspector_font.trim();
        if signs.asked.as_deref() != Some(own) && self.terminal.view.as_ref().is_some_and(is_wanted)
        {
            let own = own.to_owned();
            signs.asked = Some(own.clone());
            signs.coming = Some(self.engines.long_errand(move || find(&own)));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: [f32; 2] = [8.0, 18.0];

    #[test]
    fn the_shapes_of_prompts_are_drawn_and_nothing_else_is() {
        for letter in '\u{e0b0}'..='\u{e0bf}' {
            assert!(shape(letter, CELL, Color::WHITE).is_some(), "{letter:?}");
            assert!(!needs_font(letter));
        }
        for letter in ['a', '\u{e0af}', '\u{e0c0}', '\u{2588}', '漢'] {
            assert!(shape(letter, CELL, Color::WHITE).is_none(), "{letter:?}");
        }
        assert!(needs_font('\u{e0a0}') && needs_font('\u{f07b}') && needs_font('\u{f0a1e}'));
        assert!(!needs_font('a') && !needs_font('\u{2588}'));
    }

    #[test]
    fn a_font_whose_pictures_are_as_wide_as_letters_is_taken_first() {
        let mut names = [
            "Hack Nerd Font Propo",
            "MesloLGS NF",
            "CaskaydiaCove Nerd Font Mono",
            "Symbols Nerd Font Mono",
        ];
        names.sort_by_key(|name| rank(name));
        assert_eq!(names[0], "Symbols Nerd Font Mono");
        assert_eq!(names[1], "CaskaydiaCove Nerd Font Mono");
        assert_eq!(names[2], "MesloLGS NF");
        for other in ["Cascadia Mono", "Consolas", "Confetti", "NFL Sans"] {
            assert_eq!(rank(other), None, "{other}");
        }
    }
}
