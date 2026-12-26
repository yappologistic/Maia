//! Jump: folders gone to before, the most used first, with those that zoxide knows.

use maia_find::jump::{Jump, Visit};
use maia_ui::{folder_sign, found, style};
use rune::{El, Tx};

use super::Typed;
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finds, How, Row};
use crate::tab::Moment;

/// Bars that show how used a folder is.
const BARS: u8 = 5;

/// What Jump lists.
pub struct Jumps {
    jump: Jump,
}

impl Jumps {
    /// Starts to look for the folders.
    pub fn new(app: &App) -> Self {
        let visits = app.saved.visits.iter().map(|(path, visit)| {
            let at = visit.at.cast_signed();
            (path.clone(), Visit { n: visit.n, at })
        });
        let (here, now) = (app.tab().path.clone(), maia_base::time::now());
        let (tools, wake) = (&app.engines.around.tools, app.engines.bell.wake());
        Self {
            jump: Jump::start(&visits.collect(), here, now, tools, wake),
        }
    }

    fn bars(app: &App, level: u8) -> El {
        let c = &app.look.colors;
        let bar = |at: u8| {
            rune::el()
                .size(3.0, 4.0 + 2.0 * f32::from(at))
                .radius(1.0)
                .fill(if at < level { c.accent } else { c.press })
        };
        rune::row()
            .gap(2.0)
            .items_end()
            .a11y_hidden()
            .children((0..BARS).map(bar))
    }
}

impl Finds for Jumps {
    const KEY: &'static str = "jump";

    fn label(&self) -> String {
        "Jump to a folder".into()
    }

    fn count(&self) -> usize {
        self.jump.rows().len()
    }

    fn id(&self, at: usize) -> String {
        let row = self.jump.rows().get(at);
        row.map(|row| row.path.display().to_string())
            .unwrap_or_default()
    }

    fn row(&self, app: &App, at: usize, _: &Typed, _: bool) -> Row {
        let (look, c) = (&app.look, &app.look.colors);
        let Some(row) = self.jump.rows().get(at) else {
            return finder::heading(app, "", 0);
        };
        let name = found(look, &row.text, &self.jump.typed(row), style::TEXT, c.ink);
        let parts = vec![
            folder_sign(look, 16.0, None, None),
            name.truncate_head().shrink(),
            rune::spacer(),
            Self::bars(app, row.level),
        ];
        Row::new(row.text.clone(), parts)
    }

    fn typed(&mut self, _: &mut App, text: &str) {
        self.jump.ask(text);
    }

    fn choose(&mut self, app: &mut App, at: usize, how: How, _: &mut Tx) -> News {
        let Some(row) = self.jump.rows().get(at) else {
            return News::None;
        };
        let (id, to) = (app.panels.active(), Moment::new(row.path.clone()));
        match how {
            How::Here => app.go(id, to),
            How::Aside => app.new_tab(id, to, true),
        }
        News::Close
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        if self.jump.poll() {
            News::Some
        } else {
            News::None
        }
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(
            app,
            "No folder like that yet: those you go to are remembered",
        )
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![("Enter", "Go"), ("Ctrl+Enter", "New tab")]
    }
}
