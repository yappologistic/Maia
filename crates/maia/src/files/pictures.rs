//! Pictures turned, made smaller, and cut to a part.

pub mod crop;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use maia_media::facts::dimensions;
use maia_media::picture;
use maia_ops::Task;
use maia_ops::picture::{Edit, Size, Turn, available, can_change};
use rune::Tx;

use crate::app::App;
use crate::ask::Name;

/// Small enough to be read in an instant: only the size is wanted.
const GLANCE: u32 = 16;

impl App {
    /// The pictures that are chosen, when there are any and they can be changed.
    fn chosen_pictures(&mut self) -> Option<Vec<PathBuf>> {
        const WHY: &str = "Choose pictures first";
        let mut pictures = self.files_on_disk(WHY)?;
        pictures.retain(|path| can_change(path));
        if pictures.is_empty() {
            self.notices.say(WHY);
            return None;
        }
        if let Err(why) = available(&self.engines.around.tools) {
            self.notices.complain(why);
            return None;
        }
        Some(pictures)
    }

    /// Turns the pictures that are chosen by a quarter.
    pub(super) fn turn_chosen(&mut self, way: Turn) {
        if let Some(pictures) = self.chosen_pictures() {
            self.turn_pictures(pictures, way);
        }
    }

    /// Makes copies of the chosen pictures in another size.
    pub(super) fn resize_pictures(&mut self, size: Size) {
        if let Some(pictures) = self.chosen_pictures() {
            self.start(Task::Picture(Edit::Resize { pictures, size }), None);
        }
    }

    /// Asks for the size of such copies.
    pub(super) fn resize_as_typed(&mut self, tx: &mut Tx) {
        let Some(pictures) = self.chosen_pictures() else {
            return;
        };
        let one = match pictures.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        let ask = move |now: String| {
            let what = super::common::what(&pictures);
            let title = format!("Resize a copy of {what}");
            let about = "Type its longer side, its width × height, or a percentage. It keeps its \
                         shape, and the original stays.";
            Name::new(title, &now, "Make Copy", move |app, typed, _| {
                let size = Size::typed(typed).ok_or(Size::HINT)?;
                let pictures = pictures.clone();
                app.start(Task::Picture(Edit::Resize { pictures, size }), None);
                Ok(())
            })
            .about(about)
            .hint("1280, 1280 × 720 or 50%")
        };
        let Some(one) = one else {
            return ask(String::new()).open(self, tx);
        };
        self.later(
            move || picture::load(&one, GLANCE).map(|picture| dimensions(picture.size)),
            move |app, now, tx| ask(now.unwrap_or_default()).open(app, tx),
        );
    }

    /// Lets a part of the picture that is chosen be drawn, for a copy of it.
    pub(super) fn crop_picture(&mut self) {
        let Some(pictures) = self.chosen_pictures() else {
            return;
        };
        match pictures.as_slice() {
            [one] => crop::open(self, one.clone()),
            _ => self.notices.say("Choose one picture first"),
        }
    }
}
