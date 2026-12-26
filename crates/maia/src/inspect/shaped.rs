//! A text that is also shown as what it means: a document laid out, data as a tree, a table.

use maia_config::Command;
use maia_config::settings::SourceViews;
use maia_text::preview::Kind;
use maia_ui::{IconButton, icons};
use rune::{El, KeyEvent, Tx};

use super::facts::Fact;
use super::show::{Place, Show};
use super::subject::Subject;
use super::text::Text;
use crate::app::App;
use crate::keys;
use crate::panels::Id;
use crate::popup::Lines;

/// Both of them.
pub struct Shaped {
    text: Text,
    shape: Box<dyn Show>,
    kind: Kind,
    /// Shows it as it is written, whatever is wanted, as something is looked for in it.
    is_searched: bool,
}

impl Shaped {
    /// `shape` is what was made of `text`.
    pub fn new(text: Text, shape: Box<dyn Show>, kind: Kind) -> Self {
        Self {
            text,
            shape,
            kind,
            is_searched: false,
        }
    }

    fn setting(kind: Kind, views: &mut SourceViews) -> &mut bool {
        match kind {
            Kind::Markdown => &mut views.markdown,
            Kind::Table => &mut views.table,
            _ => &mut views.data,
        }
    }

    fn is_source(&self, app: &App) -> bool {
        self.is_searched || *Self::setting(self.kind, &mut app.settings.source_views.clone())
    }

    fn now(&self, app: &App) -> &dyn Show {
        if self.is_source(app) {
            &self.text
        } else {
            self.shape.as_ref()
        }
    }

    fn now_mut(&mut self, app: &App) -> &mut dyn Show {
        if self.is_source(app) {
            &mut self.text
        } else {
            self.shape.as_mut()
        }
    }
}

impl Show for Shaped {
    fn view(&self, app: &App, at: Place) -> El {
        self.now(app).view(app, at)
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let mut parts = self.now(app).bar(app, at);
        if parts.is_empty() {
            parts.push(rune::el().grow(1.0));
        }
        let command = Command::InspectorSource;
        let id = at.panel;
        parts.push(
            IconButton::new(&app.look, at.key("source"), &icons::CODE, "Source")
                .size(24.0)
                .keys(keys::caps(&app.keymap, command))
                .on(self.is_source(app))
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.panels.focus(id);
                    app.run(command, tx);
                })
                .el(),
        );
        parts
    }

    fn facts(&self, app: &App) -> Vec<Fact> {
        let mut facts = self.shape.facts(app);
        facts.extend(self.text.facts(app));
        facts
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, panel: Id, lines: &mut Lines) {
        lines
            .named(app, Command::InspectorSource, Some(&icons::CODE), "Source")
            .rule();
        self.now(app).menu(app, panel, lines);
    }

    fn can(&self, command: Command) -> bool {
        match command {
            Command::InspectorSource => true,
            _ => self.text.can(command),
        }
    }

    fn is_on(&self, app: &App, command: Command) -> Option<bool> {
        match command {
            Command::InspectorSource => Some(self.is_source(app)),
            _ => self.now(app).is_on(app, command),
        }
    }

    fn run(&mut self, app: &mut App, at: Id, command: Command, tx: &mut Tx) {
        match command {
            Command::InspectorSource => {
                let is_source = self.is_source(app);
                *Self::setting(self.kind, &mut app.settings.source_views) = !is_source;
                self.is_searched = false;
                app.settings_changed();
                tx.instant();
            }
            Command::FindInPreview => self.text.run(app, at, command, tx),
            _ => self.now_mut(app).run(app, at, command, tx),
        }
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        self.now_mut(app).key(app, at, event, tx)
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        // What is looked for is found in the text, not in what was made of it.
        let is_searched = self.text.is_searched();
        let mut changed = is_searched != std::mem::replace(&mut self.is_searched, is_searched);
        changed |= self.text.poll(app, at);
        changed | self.shape.poll(app, at)
    }

    fn follow(&mut self, mut old: Box<dyn Show>) {
        if let Some(old) = old.as_a_mut::<Self>() {
            let nothing = || Box::new(super::sign::Sign::new(None));
            self.shape
                .follow(std::mem::replace(&mut old.shape, nothing()));
            self.text.take_over(&mut old.text);
        }
    }

    fn keeps_up(&mut self, subject: &Subject) -> bool {
        self.text.keeps_up(subject)
    }

    fn parts(&self) -> Vec<&dyn Show> {
        vec![&self.text, self.shape.as_ref()]
    }

    fn parts_mut(&mut self) -> Vec<&mut dyn Show> {
        vec![&mut self.text, self.shape.as_mut()]
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        self.text.is_busy() || self.shape.is_busy()
    }
}
