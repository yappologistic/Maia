//! What every preview can do.

use std::any::Any;

use maia_config::Command;
use rune::{El, KeyEvent, Tx};

use super::bar;
use super::facts::Fact;
use super::subject::Subject;
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// Where a preview is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// The panel it belongs to.
    pub panel: Id,
    /// Another number for every other file, for the keys of what must begin anew with it.
    pub serial: u64,
    /// The room for it.
    pub size: [f32; 2],
}

impl Place {
    /// A key for the part `name` of the preview.
    pub fn key(&self, name: &str) -> String {
        format!("show/{}/{}/{name}", self.panel, self.serial)
    }

    /// What is left of it below something so `high`.
    pub fn below(self, high: f32) -> Self {
        let size = [self.size[0], (self.size[1] - high).max(0.0)];
        Self { size, ..self }
    }
}

/// The preview of one file. Each kind is a type of its own that keeps its own state.
pub trait Show: Any + Send {
    /// How it is drawn in its place, below the name of the file.
    fn view(&self, app: &App, at: Place) -> El;

    /// Its own words and buttons in the line below it.
    fn bar(&self, _app: &App, _at: Place) -> Vec<El> {
        Vec::new()
    }

    /// What it knows about the file that others do not.
    fn facts(&self, _app: &App) -> Vec<Fact> {
        Vec::new()
    }

    /// Whether it shows text, which can be made larger and smaller.
    fn has_letters(&self) -> bool {
        false
    }

    /// What the menu of the preview offers for it.
    fn menu(&self, app: &App, _panel: Id, lines: &mut Lines) {
        if self.has_letters() {
            bar::text_sizes(app, lines);
        }
    }

    /// Whether it does something at `command`.
    fn can(&self, _command: Command) -> bool {
        false
    }

    /// Whether what `command` turns on is on; `None` when it turns nothing on here.
    fn is_on(&self, _app: &App, _command: Command) -> Option<bool> {
        None
    }

    /// Does `command`. It is not in its panel meanwhile.
    fn run(&mut self, _app: &mut App, _at: Id, _command: Command, _tx: &mut Tx) {}

    /// A key while the preview has the keyboard. True when it was for it.
    fn key(&mut self, _app: &mut App, _at: Id, _event: &KeyEvent, _tx: &mut Tx) -> bool {
        false
    }

    /// Takes in what came in the background. True when something is to be drawn anew. It is not
    /// in its panel meanwhile.
    fn poll(&mut self, _app: &mut App, _at: Id) -> bool {
        false
    }

    /// The file has changed and this was read anew: takes over from `old` what the person did.
    fn follow(&mut self, _old: Box<dyn Show>) {}

    /// The file has changed and is `subject` now. True when this sees to that itself and need not
    /// be read anew.
    fn keeps_up(&mut self, _subject: &Subject) -> bool {
        false
    }

    /// Whether something in it would be lost if it went.
    fn holds_on(&self) -> bool {
        false
    }

    /// The previews that it is made of, when it is made of others.
    fn parts(&self) -> Vec<&dyn Show> {
        Vec::new()
    }

    /// The same, to change them.
    fn parts_mut(&mut self) -> Vec<&mut dyn Show> {
        Vec::new()
    }

    /// Whether something is still being read, for pictures and tests.
    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        false
    }
}

impl dyn Show {
    /// This as a `T`, or the part of it that is one.
    pub fn as_a<T: Show>(&self) -> Option<&T> {
        let this: &dyn Any = self;
        this.downcast_ref()
            .or_else(|| self.parts().into_iter().find_map(<dyn Show>::as_a))
    }

    /// The same, to change it.
    pub fn as_a_mut<T: Show>(&mut self) -> Option<&mut T> {
        if (self as &dyn Any).is::<T>() {
            return (self as &mut dyn Any).downcast_mut();
        }
        self.parts_mut().into_iter().find_map(<dyn Show>::as_a_mut)
    }
}
