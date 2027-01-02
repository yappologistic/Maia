//! What stands for a file that has no preview: its sign, and why.

use maia_ui::{style, words};
use rune::{Align, El};

use super::show::{Place, Show};
use crate::app::App;

/// The sign of a file, large.
pub struct Sign {
    why: Option<String>,
}

impl Sign {
    /// With `why` there is nothing else to see, when there is something to say about that.
    pub fn new(why: Option<String>) -> Self {
        Self { why }
    }

    /// Why there is no more to see.
    pub fn why(&self) -> Option<&str> {
        self.why.as_deref()
    }
}

impl Show for Sign {
    fn view(&self, app: &App, at: Place) -> El {
        let c = &app.look.colors;
        let [wide, high] = at.size;
        let side = (wide.min(high) * 0.42).clamp(28.0, 128.0);
        let subject = app.inspect.now(at.panel).map(|now| &now.subject);
        let why = self.why.as_ref().filter(|_| high > 90.0).map(|why| {
            words(why.clone(), style::TEXT, c.quiet)
                .align(Align::Center)
                .max_w(300.0)
        });
        rune::col()
            .size(wide, high)
            .center()
            .px(24.0)
            .gap(12.0)
            .children(subject.map(|subject| subject.sign(app, side)))
            .children(why)
    }
}
