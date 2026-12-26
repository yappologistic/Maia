//! Waiting for a program that reads a file.

use std::time::{Duration, Instant};

use maia_ui::{line, spinner, style, words};
use rune::{Align, El};

use crate::app::App;
use crate::panels::Id;

/// Nothing is said about what takes less than this.
const QUIET: Duration = Duration::from_millis(200);

/// Since when something is waited for.
#[derive(Clone, Copy)]
pub struct Wait(Instant);

impl Wait {
    /// It begins now.
    pub fn new() -> Self {
        Self(Instant::now())
    }

    /// Has the window woken for the moment when there is something to say. True at that moment.
    pub fn poll(self, app: &mut App, id: Id) -> bool {
        let passed = self.0.elapsed();
        if let Some(left) = QUIET.checked_sub(passed) {
            app.inspect.wake(id, left);
        }
        (QUIET..QUIET * 2).contains(&passed)
    }

    /// What is shown meanwhile. `what` says it when it is not plain.
    pub fn el(self, app: &App, size: [f32; 2], what: &str) -> El {
        let look = &app.look;
        let place = rune::col().size(size[0], size[1]).center().gap(12.0);
        if self.0.elapsed() < QUIET {
            return place;
        }
        let words = (!what.is_empty()).then(|| line(what, style::TEXT, look.colors.quiet));
        place
            .child(spinner(look, 20.0, look.colors.faint))
            .children(words)
    }
}

/// Why there is nothing else to see, in the middle.
pub fn said(app: &App, size: [f32; 2], what: &str) -> El {
    let words = words(what.to_owned(), style::TEXT, app.look.colors.quiet);
    rune::col()
        .size(size[0], size[1])
        .center()
        .px(24.0)
        .child(words.align(Align::Center))
}
