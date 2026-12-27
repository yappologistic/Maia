//! Select Matching: chooses what is listed by a pattern for its name.

use maia_base::say;
use maia_find::pattern::{Pattern, told};
use maia_ui::{Button, Dialog as Sheet, Kind, TextField, icons, line, style};
use rune::{Cx, El, KeyEvent, TextEdit, Tx};

use super::rows;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::tab::{Glance, Tab};

#[derive(Default)]
struct Matching {
    typed: TextEdit,
    /// How many match, when something is typed.
    count: Option<usize>,
}

pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let mut matching = Matching {
        typed: TextEdit::new(text),
        ..Matching::default()
    };
    matching.look(app);
    app.show(matching);
}

/// The items listed that `pattern` fits, in order. What is only there to show where they are is
/// not one of them.
fn fitting(tab: &Tab, pattern: &Pattern) -> Vec<u32> {
    if !tab.is_here() {
        return Vec::new();
    }
    let listed = tab.view.items.iter().copied();
    let fits = |id: &u32| {
        if tab.view.dimmed.has(*id) {
            return false;
        }
        if !pattern.is_path() {
            return tab
                .item(*id)
                .is_some_and(|item| pattern.matches(&item.text()));
        }
        let path = tab.path_of(*id);
        let below = path
            .as_ref()
            .and_then(|path| path.strip_prefix(tab.listing.root()).ok());
        below.is_some_and(|below| pattern.matches(&below.to_string_lossy()))
    };
    listed.filter(fits).collect()
}

impl Matching {
    fn look(&mut self, app: &App) {
        let pattern = Pattern::new(&self.typed.text);
        self.count = pattern.map(|pattern| fitting(app.tab(), &pattern).len());
    }

    fn choose(&self, app: &mut App) -> News {
        let Some(pattern) = Pattern::new(&self.typed.text) else {
            return News::None;
        };
        let tab = app.tab_mut();
        let found = fitting(tab, &pattern);
        for id in &found {
            if !tab.choice.marks.has(*id) {
                tab.choice.toggle(*id);
            }
        }
        let is_there = tab
            .choice
            .cursor
            .is_some_and(|id| tab.choice.marks.has(id) && tab.view.has(id));
        if let Some(first) = found.first().filter(|_| !is_there) {
            // The keyboard goes to what was chosen, unless it is on something chosen already.
            tab.choice.cursor = Some(*first);
            tab.glance = Some(Glance::Cursor);
        }
        app.notices.say(told(found.len(), &self.typed.text));
        News::Close
    }
}

impl Dialog for Matching {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let field = TextField::new(look, "matching/field", &self.typed, "Pattern")
            .first()
            .hint("*.jpg, IMG_*, *.{png,gif}, src/*.rs")
            .icon(&icons::ASTERISK)
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.typed),
                rows::on(|it: &mut Self, app, _| {
                    it.look(app);
                    News::Some
                }),
                |_: &mut App, _: &mut Tx| {},
            );
        let all = say::count(app.tab().view.items.len(), "item", "items");
        let note = match self.count {
            None => format!("{all} listed. * stands for any letters, ? for one."),
            Some(count) => format!("{} of {all} match", say::number(count as u64)),
        };
        Sheet::new(look, "matching", "Select Matching")
            .width(420.0)
            .body([
                field,
                line(note, style::META, look.colors.quiet).role("status"),
            ])
            .foot([
                Button::new(look, "matching/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "matching/yes", "Select")
                    .kind(Kind::Main)
                    .off(self.count.unwrap_or(0) == 0)
                    .on_press(rows::on(|it: &mut Self, app, _| it.choose(app)))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if rows::is_return(event, tx) {
            return self.choose(app);
        }
        News::None
    }
}
