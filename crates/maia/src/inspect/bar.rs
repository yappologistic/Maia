//! What several previews have in the line below them and in their menus.

use maia_config::Command;
use maia_ui::{IconButton, Item, Look, icons, line, style};
use rune::{El, Icon, Tx};

use super::show::{Place, Show};
use crate::app::App;
use crate::keys;
use crate::panels::Id;
use crate::popup::Lines;

/// Words that have the line for themselves.
pub fn told(app: &App, words: String) -> Vec<El> {
    let words = line(words, style::META, app.look.colors.quiet);
    vec![words.grow(1.0).min_w(0.0).shrink()]
}

/// Something a preview of the kind `T` does itself, at a key of its own.
pub struct Deed<T> {
    label: &'static str,
    key: &'static str,
    does: fn(&mut T),
}

impl<T: Show> Deed<T> {
    /// `key` is what the person presses for the same.
    pub fn new(label: &'static str, key: &'static str, does: fn(&mut T)) -> Self {
        Self { label, key, does }
    }

    /// Does it to the preview in the panel `id`, when that still is one.
    fn go(does: fn(&mut T), app: &mut App, id: Id) {
        if let Some(show) = app.inspect.show_as::<T>(id) {
            does(show);
        }
    }

    /// Its button, which is known as `name` whatever it says.
    pub fn button<'a>(
        &self,
        look: &'a Look,
        at: Place,
        name: &str,
        icon: &'static Icon,
    ) -> IconButton<'a> {
        let (id, does) = (at.panel, self.does);
        IconButton::new(look, at.key(name), icon, self.label)
            .keys(vec![self.key.to_owned()])
            .size(24.0)
            .on_press(move |app: &mut App, _: &mut Tx| Self::go(does, app, id))
    }

    /// Its line in the menu.
    pub fn line(&self, id: Id, icon: Option<&'static Icon>, lines: &mut Lines) {
        let does = self.does;
        let item = Item::act(self.label)
            .signed(icon)
            .keyed(vec![self.key.to_owned()]);
        lines.line(item, move |app: &mut App, _| Self::go(does, app, id));
    }
}

/// A button for `command`, which every preview has at the same keys.
pub fn command<'a>(
    app: &'a App,
    at: Place,
    command: Command,
    icon: &'static Icon,
    label: &str,
) -> IconButton<'a> {
    let id = at.panel;
    IconButton::new(&app.look, at.key(label), icon, label)
        .size(24.0)
        .keys(keys::caps(&app.keymap, command))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(command, tx);
        })
}

/// The lines of a menu for what is written in lines, to be read or to be changed.
pub fn for_lines(app: &App, lines: &mut Lines) {
    lines
        .named(app, Command::FindInPreview, Some(&icons::SEARCH), "Find")
        .rule()
        .named(app, Command::InspectorLineNumbers, None, "Line Numbers")
        .named(app, Command::InspectorWrap, None, "Wrap Lines");
}

/// The lines of a menu that make the text of previews larger or smaller.
pub fn text_sizes(app: &App, lines: &mut Lines) {
    let change = |by: Option<i32>| {
        move |app: &mut App, tx: &mut Tx| {
            app.inspect.options.enlarge(by);
            tx.instant();
        }
    };
    lines
        .rule()
        .line(
            Item::act("Larger Text").signed(&icons::ZOOM_IN),
            change(Some(1)),
        )
        .line(
            Item::act("Smaller Text").signed(&icons::ZOOM_OUT),
            change(Some(-1)),
        );
    if app.inspect.options.step() != 0 {
        lines.line(Item::act("Usual Text Size"), change(None));
    }
}
