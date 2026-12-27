//! What is said in place of a list that has nothing in it, and the ways on from there.

use maia_base::say;
use maia_base::words::BIN;
use maia_config::Command;
use maia_ops::archive::Lock;
use maia_ui::{Button, empty, hint, icons, spinner, style};
use rune::{El, Icon, Tx};

use crate::app::App;
use crate::keys::caps;
use crate::panel::Panel;
use crate::panels::Id;
use crate::place;
use crate::tab::{Tab, Trouble};

/// Why a list has nothing in it.
pub struct Nothing {
    icon: &'static Icon,
    /// In a few words.
    pub title: String,
    why: &'static str,
    ways: Vec<Way>,
}

/// What brings something into the list.
#[derive(Clone, Copy)]
enum Way {
    /// To clear the filter.
    Clear,
    /// A command, and what it does here.
    Run(Command, &'static str),
}

impl Nothing {
    fn new(icon: &'static Icon, title: impl Into<String>) -> Self {
        Self {
            icon,
            title: title.into(),
            why: "",
            ways: Vec::new(),
        }
    }

    fn why(self, why: &'static str) -> Self {
        Self { why, ..self }
    }

    fn way(mut self, way: Way) -> Self {
        self.ways.push(way);
        self
    }

    /// Why the list of `tab` has nothing in it, when it has not.
    pub fn of(app: &App, tab: &Tab) -> Option<Self> {
        if let Some(trouble) = &tab.trouble {
            return Some(Self::with(trouble, tab.waits()));
        }
        let is_empty = tab.view.items.is_empty() && tab.view.groups.is_empty();
        (is_empty && !tab.is_busy()).then(|| Self::left(app, tab))
    }

    /// The place cannot be listed.
    fn with(trouble: &Trouble, waits: bool) -> Self {
        match trouble {
            Trouble::Gone if waits => Self::new(&icons::FOLDER, "This folder is not there")
                .why("It may be on a drive that is not connected."),
            Trouble::Gone => Self::new(&icons::FOLDER, "This folder is not there any more")
                .why("It was moved, renamed or deleted."),
            Trouble::Said(_) => Self::new(&icons::LOCK, "This folder cannot be read"),
            Trouble::Locked(_, lock) => {
                Self::new(&icons::LOCK, "This archive is locked").why(match lock {
                    Lock::NeedsPassword => "What is in it can be seen once its password is known.",
                    Lock::WrongPassword => "The password was not right.",
                })
            }
        }
    }

    /// Nothing here fits what is `typed` in the filter: it may be found where that does not look.
    fn missed(tab: &Tab, typed: &str) -> Self {
        let (inside, folders) = (Command::ContentSearch, Command::CodeSearch);
        let (it, on) = if tab.contents.is_some() {
            let title = format!("No file here has “{typed}” in it");
            let on = Way::Run(folders, "look in the folders too");
            (Self::new(&icons::TEXT_SEARCH, title), on)
        } else {
            let title = format!("Nothing matches “{typed}”");
            let on = Way::Run(inside, "look inside the files");
            (Self::new(&icons::SEARCH, title), on)
        };
        let it = it.way(Way::Clear);
        let has_files = tab.is_real() && tab.smart.is_none();
        let it = if has_files { it.way(on) } else { it };
        it.way(Way::Run(
            Command::SearchEverywhere,
            "search the home folder",
        ))
    }

    /// Nothing is left of what is there, or nothing is there.
    fn left(app: &App, tab: &Tab) -> Self {
        if let Some(typed) = tab.not_found() {
            Self::missed(tab, typed)
        } else if place::is_computer(&tab.path) {
            Self::new(&icons::HARD_DRIVE, "No drives")
                .why("Drives show up here when they are mounted or plugged in.")
        } else if tab.only_changed {
            Self::new(&icons::GIT_BRANCH, "Nothing changed here")
                .why("Every file is as it was in the last commit.")
        } else if !tab.settings.only_types.is_empty() {
            Self::new(&icons::FUNNEL, "Nothing of the types you chose")
                .way(Way::Run(Command::TypesFilter, "choose others"))
        } else if tab.smart.is_some() {
            Self::new(&icons::SEARCH, "Nothing found").why("New files that fit show up here.")
        } else if tab.view.hidden > 0 {
            let count = say::count(tab.view.hidden, "hidden item", "hidden items");
            Self::new(&icons::EYE_OFF, count).way(Way::Run(Command::ToggleHidden, "show"))
        } else {
            let empty = Self::new(&icons::FOLDER_OPEN, "This folder is empty");
            let bin = app.engines.around.bin.around(&tab.path);
            if bin == Some(&*tab.path) {
                Self::new(&icons::TRASH_2, format!("{BIN} is empty"))
            } else if bin.is_some() {
                empty
            } else if tab.is_real() || tab.archive.is_some() {
                let paste = Way::Run(Command::Paste, "paste here");
                empty
                    .way(paste)
                    .way(Way::Run(Command::NewFolder, "new folder"))
            } else {
                empty
            }
        }
    }
}

/// What is said in place of the list of `panel` when that has nothing in it.
pub fn nothing(app: &App, panel: &Panel) -> Option<El> {
    let (look, tab) = (&app.look, panel.tab());
    let Some(it) = Nothing::of(app, tab) else {
        let waits = tab.view.items.is_empty() && tab.view.groups.is_empty();
        // A folder that comes at once does not flash a sign that it is coming.
        let ring = || spinner(look, 20.0, look.colors.faint);
        return waits.then(|| rune::col().w_full().h_full().center().child(ring()));
    };
    let why = match &tab.trouble {
        Some(Trouble::Said(why)) => why,
        _ => it.why,
    };
    let said = empty(look, it.icon, it.title, why, button(app, panel));
    let ways = it.ways.iter().map(|way| way.draw(app, panel.id));
    let ways = rune::row()
        .flex_wrap()
        .justify_center()
        .gap(4.0)
        .mt(8.0)
        .children(ways);
    Some(if it.ways.is_empty() {
        said
    } else {
        said.child(ways)
    })
}

/// What helps where the place cannot be listed.
fn button<'a>(app: &'a App, panel: &Panel) -> Option<Button<'a>> {
    let (look, id) = (&app.look, panel.id);
    match &panel.tab().trouble {
        Some(Trouble::Gone) if panel.tab().waits() => {
            Some(Button::new(look, "look-again", "Look Again").on_press(
                move |app: &mut App, _: &mut Tx| {
                    app.panels.focus(id);
                    app.look_for_lost();
                },
            ))
        }
        Some(Trouble::Locked(..)) => Some(
            Button::new(look, "unlock", "Enter Password…")
                .on_press(|app: &mut App, _: &mut Tx| app.unlock_tab()),
        ),
        _ => None,
    }
}

impl Way {
    /// The keys and what they do in the panel `id`, to press as well.
    fn draw(self, app: &App, id: Id) -> El {
        let look = &app.look;
        let (keys, does) = match self {
            Self::Clear => (vec!["Esc".to_owned()], "clear the filter"),
            Self::Run(command, does) => (caps(&app.keymap, command), does),
        };
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        let el = hint(look, &keys, does)
            .key(does)
            .px(8.0)
            .h(26.0)
            .radius(look.corner(style::CONTROL))
            .role("button")
            .label(does);
        look.answers(el, None)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.panels.focus(id);
                match self {
                    Self::Clear => app.clear_filter(id, tx),
                    Self::Run(command, _) => app.run(command, tx),
                }
            })
    }
}
