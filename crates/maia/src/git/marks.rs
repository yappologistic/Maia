//! The marks of changed files in lists: a letter at the end of a name, or a dot at a tile's
//! picture where there is no room for one.

use maia_git::changed::Change;
use maia_git::status::Mark;
use maia_ui::{Look, dot, line, style};
use rune::{Align, Color, El};

use crate::tab::Tab;

/// The purple of a conflict, on light and on dark.
const CONFLICT: [u32; 2] = [0x0093_35a8, 0x00d0_87e0];

/// What a mark says: its letter, its word and its colour.
#[derive(Clone, Copy, Debug)]
pub struct Sign {
    /// "M", as git writes it.
    pub letter: &'static str,
    /// "Modified"
    pub word: &'static str,
    /// Told apart by its hue.
    pub color: Color,
}

/// How `mark` is shown.
pub fn sign_of_mark(look: &Look, mark: Mark) -> Sign {
    let c = &look.colors;
    let (letter, word, color) = match mark {
        Mark::Modified => ("M", "Modified", c.warn),
        Mark::Staged => ("S", "Staged", c.good),
        Mark::Untracked => ("U", "Not tracked", c.quiet),
        Mark::Deleted => ("D", "Deleted", c.danger),
        Mark::Renamed => ("R", "Renamed", c.accent_text),
        Mark::Conflict => ("!", "In conflict", c.either(CONFLICT)),
        Mark::Inside => ("", "Changes inside", c.warn),
    };
    Sign {
        letter,
        word,
        color,
    }
}

/// How the change of a file in a commit is shown.
pub fn sign_of_change(look: &Look, change: Change) -> Sign {
    let c = &look.colors;
    let (letter, word, color) = match change {
        Change::Added => ("A", "Added", c.good),
        Change::Modified => ("M", "Modified", c.warn),
        Change::Deleted => ("D", "Deleted", c.danger),
        Change::Renamed => ("R", "Renamed", c.accent_text),
        Change::Copied => ("C", "Copied", c.accent_text),
        Change::TypeChanged => ("T", "Another type", c.warn),
        Change::Untracked => ("U", "Not tracked", c.quiet),
        Change::Conflict => ("!", "In conflict", c.either(CONFLICT)),
    };
    Sign {
        letter,
        word,
        color,
    }
}

/// What the mark of the item `id` says, for those who hear the item.
pub fn in_words(look: &Look, tab: &Tab, id: u32) -> Option<&'static str> {
    Some(sign_of_mark(look, tab.mark_of(id)?).word)
}

/// The mark of the item `id` for the end of its row.
pub fn at_end(look: &Look, tab: &Tab, id: u32) -> Option<El> {
    let sign = sign_of_mark(look, tab.mark_of(id)?);
    let shown = if sign.letter.is_empty() {
        dot(sign.color, 6.0)
    } else {
        line(sign.letter, style::HEAD, sign.color)
            .align(Align::Center)
            .a11y_hidden()
    };
    // Not cut off with a long name, and at the same place in every row.
    let place = rune::row().size(20.0, 18.0).center();
    Some(place.role("img").label(sign.word).child(shown))
}

/// `picture`, the sign of the item `id` in a tile, with its mark at the lower right corner.
pub fn at_corner(look: &Look, tab: &Tab, id: u32, size: f32, picture: El) -> El {
    let Some(mark) = tab.mark_of(id) else {
        return picture;
    };
    let sign = sign_of_mark(look, mark);
    let across = (size * 0.2).clamp(9.0, 14.0);
    let ring = 2.0;
    let whole = across + 2.0 * ring;
    let inner = if mark == Mark::Inside {
        // Hollow: it is not the folder itself.
        rune::el()
            .size(across, across)
            .radius(across / 2.0)
            .border(2.5, sign.color)
            .fill(look.colors.sheet)
    } else {
        dot(sign.color, across)
    };
    let spot = rune::el()
        .pin(None, None, Some(-ring), Some(-ring))
        .size(whole, whole)
        .radius(whole / 2.0)
        .center()
        .fill(look.colors.sheet)
        .role("img")
        .label(sign.word)
        .child(inner);
    rune::el().size(size, size).child(picture).child(spot)
}
