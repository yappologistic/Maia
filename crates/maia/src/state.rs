//! Parts of what a window knows that belong together and to nothing else in particular.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use rune::TextEdit;

use crate::chrome::Docking;
use crate::dialog::{Beneath, Dialog};
use crate::early::Early;
use crate::hints::{Hints, Presses};
use crate::input::Typing;
use crate::keys::Pressed;
use crate::list::band::Band;
use crate::panels::Id;
use crate::pointer::{Clicks, Down};
use crate::popup::{Hook, Popup};
use crate::rename::Rename;

/// What is open over the window.
#[derive(Default)]
pub struct Over {
    pub dialog: Option<Box<dyn Dialog>>,
    /// What the dialog was opened over.
    pub beneath: Beneath,
    /// The menu that is open.
    pub popup: Option<Popup>,
    /// Where the last one was, for a menu that comes in its place.
    pub popup_at: Option<Hook>,
}

/// What the keyboard and the pointer are in the middle of.
#[derive(Default)]
pub struct Input {
    /// The keys pressed of one that takes several.
    pub pressed: Pressed,
    /// The tags of Click by Letters while they are shown, and what is pressed by them.
    pub hints: Option<Hints>,
    pub presses: Presses,
    /// Where the pointer was pressed, until a key is.
    pub pointed: Option<[f32; 2]>,
    /// The item of a list that the button went down on last.
    pub down: Option<Down>,
    /// Which clicks on items belong together.
    pub clicks: Clicks,
    /// When the button for a second panel was last pressed.
    pub split: Option<Instant>,
    /// Whether the keyboard has moved through the window since the pointer was last pressed, or
    /// was shown where it is.
    pub by_keys: bool,
    /// Return that waits for an answer.
    pub early: Option<Early>,
    /// Letters typed over the list.
    pub typing: Typing,
    /// Takes what is typed in a field whose panel is gone.
    pub nowhere: TextEdit,
    /// Whether a drag from the box of an item carries it, and does not tick others.
    pub carries_by_box: bool,
}

/// What the person has begun in the lists and not ended yet.
#[derive(Default)]
pub struct Underway {
    /// Files that were cut and wait to be pasted.
    pub cut: HashSet<PathBuf>,
    /// The tab that is carried.
    pub docking: Option<Docking>,
    /// The rubber band.
    pub band: Option<Band>,
    /// The panel in which the button went down where a band can begin, until it comes up.
    pub band_in: Option<Id>,
    /// The item from whose box the pointer goes over others, and whether that chooses them.
    pub ticking: Option<(PathBuf, bool)>,
    /// The panel whose filter has the keyboard though it is empty.
    pub filtering: Option<Id>,
    /// The name being changed.
    pub rename: Option<Rename>,
    /// What was made just now and is given a name.
    pub name_next: Option<PathBuf>,
    /// What was made last, once its name was asked for.
    pub named_last: Option<PathBuf>,
}
