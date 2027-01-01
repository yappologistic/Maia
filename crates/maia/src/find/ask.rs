//! The question at the foot of a sheet before something is lost. The sheet stays as it is, so
//! that what is asked about can still be seen.

use maia_ui::{Button, Kind, Look, style, words};
use rune::{El, Tx};

use crate::app::App;
use crate::dialog::News;

/// A question is not answered sooner than this many seconds after it came up. One of its buttons is
/// where the one that asked was, that which goes on or the way out as the style has it, so the second
/// press of a double click would answer unread.
pub const UNREAD: f64 = 0.35;

/// A question.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// What is asked: "Move 3 folders (1.2 GB) to the trash?".
    pub words: String,
    /// What follows from it.
    pub about: String,
    /// What the button says that goes on.
    pub yes: &'static str,
    /// Whether it can't be undone.
    pub for_good: bool,
    /// Whether the button that goes on is red also where it can be undone or is asked about once
    /// more. Return presses it there.
    pub is_red: bool,
    /// When it came up, by the clock of the window.
    pub since: f64,
}

impl Ask {
    /// Whether nobody can have read it yet, so that no answer is meant.
    pub fn is_unread(&self, tx: &Tx) -> bool {
        tx.clock() - self.since < UNREAD
    }

    /// Gives the keyboard to the way out of the question at the foot of `key` when that is what
    /// Return presses. To be called when the question comes up.
    pub fn comes_up(&self, key: &str, tx: &mut Tx) {
        if self.for_good {
            tx.focus(no_key(key), true);
        }
    }

    /// What Return means while the question is there and none of its buttons has the keyboard.
    /// Where nothing brings back what is lost, it is the way out.
    pub fn on_return(&self, tx: &Tx) -> Return {
        if self.is_unread(tx) {
            Return::Unread
        } else if self.for_good {
            Return::No
        } else {
            Return::Yes
        }
    }
}

/// What Return means to a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Return {
    /// Nothing: nobody can have read the question yet.
    Unread,
    /// Go on.
    Yes,
    /// Leave everything as it is.
    No,
}

/// The key of the way out of the question at the foot of `key`.
fn no_key(key: &str) -> String {
    format!("{key}/no")
}

/// Closes a sheet, or only takes back what it asks.
pub fn close<T>(ask: &mut Option<T>) -> News {
    match ask.take() {
        Some(_) => News::Some,
        None => News::Close,
    }
}

/// The parts of a foot that asks `ask`. In a `narrow` one the buttons are below the question,
/// which is never cut: it says how much goes.
pub fn foot(
    look: &Look,
    key: &str,
    ask: &Ask,
    narrow: bool,
    yes: impl Fn(&mut App, &mut Tx) + 'static,
    no: impl Fn(&mut App, &mut Tx) + 'static,
) -> Vec<El> {
    let (c, since) = (&look.colors, ask.since);
    let kind = if ask.for_good || ask.is_red {
        Kind::Danger
    } else {
        Kind::Main
    };
    let about = (!ask.about.is_empty()).then(|| words(&*ask.about, style::META, c.quiet));
    let said = rune::col()
        .key(format!("{key}/ask"))
        .role("alert")
        .gap(1.0)
        .child(words(&*ask.words, style::LABEL, c.ink))
        .children(about);
    let no = Button::new(look, no_key(key), "Cancel")
        .on_press(once_read(since, no))
        .el();
    let yes = Button::new(look, format!("{key}/yes"), ask.yes)
        .kind(kind)
        .on_press(once_read(since, yes))
        .el();
    // Which button has the keyboard is seen from the start: the red one stands out more.
    let [no, yes] = if ask.for_good {
        [no, yes].map(El::focus_ring_always)
    } else {
        [no, yes]
    };
    // What goes on is first in the manner of Windows, and the way out last.
    let [one, other] = if look.is_windows() {
        [yes, no]
    } else {
        [no, yes]
    };
    if !narrow {
        return vec![said.grow(1.0).shrink().min_w(0.0), one, other];
    }
    let buttons = rune::row().w_full().gap(8.0).justify_end();
    vec![
        rune::col()
            .w_full()
            .gap(10.0)
            .child(said.w_full())
            .child(buttons.child(one).child(other)),
    ]
}

/// `answer` to a question that came up at `since`, for a button: nothing while it is unread.
fn once_read(
    since: f64,
    answer: impl Fn(&mut App, &mut Tx) + 'static,
) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |app, tx| {
        if tx.clock() - since >= UNREAD {
            answer(app, tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_ui::Style;

    #[test]
    fn what_goes_on_is_first_in_the_manner_of_windows_alone() {
        let ask = Ask {
            words: "Delete it?".into(),
            about: String::new(),
            yes: "Delete",
            for_good: true,
            is_red: false,
            since: 0.0,
        };
        for (style, order) in [
            (Style::Own, ["Cancel", "Delete"]),
            (Style::Windows, ["Delete", "Cancel"]),
        ] {
            let look = Look {
                style,
                ..Look::new(maia_theme::by_id("Day").colors())
            };
            let parts = foot(&look, "it", &ask, false, |_, _| {}, |_, _| {});
            let said: Vec<&str> = parts.iter().filter_map(El::label_ref).collect();
            assert_eq!(said, order);
        }
    }
}
