//! The tour of the first start, what a new version brought, and what Maia is.

mod about;
mod drawn;
mod films;
mod ink;
mod inside;
mod little;
mod news;
mod parts;
mod practice;
mod steps;
mod tour;
mod whats_new;

use maia_base::can;
use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::start::VERSION;
use about::About;
#[cfg(any(test, feature = "pictures"))]
pub use news::VERSIONS;
pub use parts::stamp;
#[cfg(test)]
pub use practice::{PLAY, TASKS};
pub use tour::{Step, Tour};
pub use whats_new::WhatsNew;

/// The version whose What's New comes by itself, since it made everything anew. Who had an older
/// one keeps a copy of the settings as they were.
pub(crate) const TOLD: &str = "0.8.0";

/// The parts of a version as numbers. What is no number counts as none.
fn version(text: &str) -> [u32; 3] {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    std::array::from_fn(|_| {
        let part = parts.next().unwrap_or("");
        let digits = part.find(|letter: char| !letter.is_ascii_digit());
        let digits = part.get(..digits.unwrap_or(part.len()));
        digits.and_then(|part| part.parse().ok()).unwrap_or(0)
    })
}

/// What a start shows by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Greeting {
    /// The tour: Maia was never here.
    Tour,
    /// What is new, over the whole window: so much is.
    Page,
    /// A few words that there is something new.
    Notice,
    /// Nothing.
    None,
}

impl Greeting {
    /// What is due for somebody who has `seen` this version.
    fn due(first: bool, seen: &str) -> Self {
        if first {
            Self::Tour
        } else if !is_told(seen) {
            Self::Page
        } else if version(seen) < version(VERSION) {
            Self::Notice
        } else {
            Self::None
        }
    }
}

/// Whether somebody who has `seen` this version knows what [`TOLD`] brought.
pub(crate) fn is_told(seen: &str) -> bool {
    version(seen) >= version(TOLD)
}

impl App {
    /// Whether nothing is to move, because the person or the system wants it so.
    fn is_still(&self) -> bool {
        self.look.still || self.is_calm()
    }

    fn show_tour(&mut self, uncalled: bool, tx: &mut Tx) {
        self.look_at_mark();
        self.look_at_setup();
        self.setup.no_folders = None;
        self.show(Tour::new(uncalled));
        tx.focus_when_shown(Step::Welcome.first(), false);
    }

    fn show_news(&mut self, tx: &mut Tx) {
        self.look_at_mark();
        self.show(WhatsNew::new());
        tx.focus_when_shown(whats_new::DONE, false);
    }

    /// On a start: what is due. That is written down at once, so that nothing comes a second time.
    /// A window that asks for a file does not call this: it is there for that alone.
    pub fn greet(&mut self) {
        let first = !self.engines.around.is_known();
        let greeting = Greeting::due(first, &self.saved.seen_version);
        if version(&self.saved.seen_version) < version(VERSION) {
            VERSION.clone_into(&mut self.saved.seen_version);
            self.keep_saved();
        }
        match greeting {
            Greeting::Tour => self.later(|| (), |app, (), tx| app.show_tour(true, tx)),
            Greeting::Page => {
                self.setup.said_updated = true;
                self.later(|| (), |app, (), tx| app.show_news(tx));
            }
            Greeting::Notice => self.say_updated(VERSION),
            Greeting::None => {}
        }
        self.tell_of_drafts();
        self.setup.is_to_answer = true;
        self.look_every_day(first);
    }

    /// Says that Maia is this version now, once for as long as the window is open: also the one
    /// that put it in place tells of it.
    pub fn say_updated(&mut self, number: &str) {
        if !std::mem::replace(&mut self.setup.said_updated, true) {
            let mut words = format!("Maia is updated to {number}");
            if can::ASKS_AFTER_UPDATE {
                words.push_str(". macOS may ask again whether it may open your folders");
            }
            self.notices
                .offer_uncalled(words, "What’s New", Command::WhatsNew);
        }
    }

    pub(super) fn run_welcome(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Welcome => self.show_tour(false, tx),
            Command::WhatsNew => self.show_news(tx),
            Command::About => {
                self.look_at_mark();
                self.show(About);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_shows_what_is_due_and_no_more() {
        assert_eq!(Greeting::due(true, ""), Greeting::Tour);
        assert_eq!(Greeting::due(false, ""), Greeting::Page);
        assert_eq!(Greeting::due(false, "0.7.12"), Greeting::Page);
        assert_eq!(Greeting::due(false, TOLD), Greeting::Notice);
        assert_eq!(Greeting::due(false, VERSION), Greeting::None);
        assert_eq!(Greeting::due(false, "99.0.0"), Greeting::None);
        assert_eq!(version("v1.2.3-rc1"), [1, 2, 3]);
        assert_eq!(version("nonsense"), [0, 0, 0]);
        assert!(version(TOLD) < version(VERSION), "a notice is due after it");
    }
}
