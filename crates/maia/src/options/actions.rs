//! The person's own actions: commands with a name that stand in the menu of files and folders.

use maia_config::settings::CustomAction;
use maia_ui::{
    Button, Dialog as Sheet, IconButton, Kind, Look, TextField, icons, line, style, switch, words,
};
use rune::{Cx, El, ScrollSpec, TextEdit, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News, edit_in};

/// Actions there can be. A menu with more is a list to search, not to read.
const MOST: usize = 64;
/// Letters one of the fields takes.
const LONGEST: usize = 2_000;
/// Under this window width the list stands above the fields.
const NARROW: f32 = 600.0;

/// The fields of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    Command,
    Extensions,
}

impl Field {
    const ALL: [Self; 3] = [Self::Name, Self::Command, Self::Extensions];

    const fn key(self) -> &'static str {
        match self {
            Self::Name => "actions/name",
            Self::Command => "actions/command",
            Self::Extensions => "actions/extensions",
        }
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Name => "Name in the menu",
            Self::Command => "Command",
            Self::Extensions => "Only for",
        }
    }

    const fn hint(self) -> &'static str {
        match self {
            Self::Name => "Edit in GIMP",
            Self::Command => "gimp %F",
            Self::Extensions => "png, jpg, xcf",
        }
    }

    const fn about(self) -> &'static str {
        match self {
            Self::Name => "",
            Self::Command => {
                "%f is the first item, %F all of them, %d the folder and %n the names, whatever is in them."
            }
            Self::Extensions => "Extensions with commas between them. Empty for all.",
        }
    }

    fn of(self, action: &mut CustomAction) -> &mut String {
        match self {
            Self::Name => &mut action.name,
            Self::Command => &mut action.command,
            Self::Extensions => &mut action.extensions,
        }
    }
}

/// What a switch is about, how it is read and how it is written.
type Switch = (
    &'static str,
    &'static str,
    fn(&CustomAction) -> bool,
    fn(&mut CustomAction, bool),
);

const SWITCHES: [Switch; 5] = [
    ("files", "For files", |it| it.files, |it, on| it.files = on),
    (
        "folders",
        "For folders",
        |it| it.folders,
        |it, on| it.folders = on,
    ),
    (
        "background",
        "For the folder that is shown, with nothing chosen",
        |it| it.background,
        |it, on| it.background = on,
    ),
    (
        "terminal",
        "In a terminal",
        |it| it.terminal,
        |it, on| it.terminal = on,
    ),
    (
        "confirm",
        "Ask before it runs",
        |it| it.confirm,
        |it, on| it.confirm = on,
    ),
];

/// The editor of the actions.
pub struct Actions {
    at: usize,
    /// What it says. Another window may put others before it, change it, or take it out.
    shown: CustomAction,
    edits: [TextEdit; 3],
    /// The one that was deleted last and where it stood, to be put back.
    deleted: Option<(usize, CustomAction)>,
}

impl Actions {
    /// The editor, at the first one.
    pub fn new(app: &App) -> Self {
        let mut it = Self {
            at: 0,
            shown: CustomAction::default(),
            edits: Default::default(),
            deleted: None,
        };
        it.turn(app, 0);
        it
    }

    /// Shows the one at `at`.
    fn turn(&mut self, app: &App, at: usize) {
        let all = &app.settings.custom_actions;
        self.at = at.min(all.len().saturating_sub(1));
        self.shown = all.get(self.at).cloned().unwrap_or_default();
        let mut now = self.shown.clone();
        for (edit, field) in self.edits.iter_mut().zip(Field::ALL) {
            *edit = TextEdit::new(field.of(&mut now).as_str());
        }
    }

    fn edit(&mut self, field: Field) -> &mut TextEdit {
        let [name, command, extensions] = &mut self.edits;
        match field {
            Field::Name => name,
            Field::Command => command,
            Field::Extensions => extensions,
        }
    }

    /// Goes after the one that is shown, wherever it is now; `false` when it is as it was no
    /// more, and another is shown.
    fn follow(&mut self, app: &App) -> bool {
        let all = &app.settings.custom_actions;
        if all.get(self.at) == Some(&self.shown) {
            return true;
        }
        let at = all.iter().position(|action| *action == self.shown);
        match at {
            Some(at) => self.at = at,
            None => self.turn(app, self.at),
        }
        at.is_some()
    }

    /// Changes the one that is shown.
    fn change(&mut self, app: &mut App, change: impl FnOnce(&mut CustomAction)) {
        if !self.follow(app) {
            return;
        }
        if let Some(action) = app.settings.custom_actions.get_mut(self.at) {
            change(action);
            self.shown.clone_from(action);
            // Nothing in a list depends on them, so nothing is read again.
            app.keep.settings();
        }
    }

    fn add(app: &mut App, tx: &mut Tx) {
        app.in_dialog(|it: &mut Self, app| {
            let all = &mut app.settings.custom_actions;
            if all.len() < MOST {
                all.push(CustomAction {
                    folders: false,
                    ..CustomAction::default()
                });
                app.keep.settings();
                it.turn(app, usize::MAX);
                tx.focus_when_shown(Field::Name.key(), false);
            }
            News::Some
        });
    }

    fn delete(app: &mut App, _: &mut Tx) {
        app.in_dialog(|it: &mut Self, app| {
            if it.follow(app) {
                let gone = app.settings.custom_actions.remove(it.at);
                it.deleted = Some((it.at, gone));
                app.keep.settings();
            }
            it.turn(app, it.at);
            News::Some
        });
    }

    fn put_back(app: &mut App, _: &mut Tx) {
        app.in_dialog(|it: &mut Self, app| {
            let all = &mut app.settings.custom_actions;
            if let Some((at, action)) = it.deleted.take_if(|_| all.len() < MOST) {
                let at = at.min(all.len());
                all.insert(at, action);
                app.keep.settings();
                it.turn(app, at);
            }
            News::Some
        });
    }

    fn list(&self, app: &App, beside: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let all = app.settings.custom_actions.iter().enumerate();
        let rows = all.map(|(at, action)| {
            let on = at == self.at;
            let name = if action.name.trim().is_empty() {
                "No name yet"
            } else {
                &action.name
            };
            let row = rune::row()
                .key(format!("actions/one/{at}"))
                .w_full()
                .h(32.0)
                .px(10.0)
                .items_center()
                .role("tab")
                .label(format!("{name}, {}", at + 1))
                .a11y_selected(on)
                .focus_selected(on)
                .radius(look.corner(style::CONTROL));
            look.answers(row, on.then_some(c.press))
                .child(line(name, style::TEXT, if on { c.ink } else { c.quiet }).grow(1.0))
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.in_dialog(|it: &mut Self, app| {
                        it.turn(app, at);
                        News::Some
                    });
                })
        });
        let list = rune::col()
            .key("actions/list")
            .gap(2.0)
            .padding(8.0)
            .role("tablist")
            .label("Your actions")
            .focus_group()
            .scroll(ScrollSpec::default())
            .children(rows);
        if beside {
            list.w(190.0).h_full()
        } else {
            list.w_full().max_h(116.0)
        }
    }

    /// The list and the fields of the one that is shown, or what to do when there is none.
    fn body(&self, app: &App, beside: bool) -> El {
        let look = &app.look;
        match app.settings.custom_actions.get(self.at) {
            None => rune::col()
                .w_full()
                .grow(1.0)
                .center()
                .child(maia_ui::empty(
                    look,
                    &icons::SQUARE_TERMINAL,
                    "No actions yet",
                    "Make one, then right-click files to run it.",
                    None,
                )),
            Some(action) => {
                let edge = if beside {
                    rune::el().w(1.0).h_full()
                } else {
                    rune::el().w_full().h(1.0)
                };
                let whole = if beside { rune::row() } else { rune::col() };
                whole
                    .w_full()
                    .grow(1.0)
                    .shrink()
                    .min_h(0.0)
                    .child(self.list(app, beside))
                    .child(edge.fill(look.colors.line))
                    .child(self.form(app, action, beside))
            }
        }
    }

    fn form(&self, app: &App, action: &CustomAction, beside: bool) -> El {
        let look = &app.look;
        let fields = self.edits.iter().zip(Field::ALL);
        let fields = fields.map(|(edit, field)| written(look, field, edit));
        let switches = SWITCHES.iter().map(|(key, label, get, set)| {
            rune::row()
                .w_full()
                .min_h(32.0)
                .gap(16.0)
                .items_center()
                .child(
                    words(*label, style::TEXT, look.colors.ink)
                        .a11y_hidden()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(switch(
                    look,
                    format!("actions/{key}"),
                    label,
                    get(action),
                    move |app: &mut App, on, _| {
                        app.in_dialog(|it: &mut Self, app| {
                            it.change(app, |action| set(action, on));
                            News::Some
                        });
                    },
                ))
        });
        let form = rune::col()
            .key("actions/form")
            .shrink()
            .min_w(0.0)
            .min_h(0.0);
        // Under the list it is as high as what is in it.
        let form = if beside {
            form.grow(1.0).h_full()
        } else {
            form.w_full()
        };
        form.scroll(ScrollSpec::default()).child(
            rune::col()
                .w_full()
                .px(20.0)
                .py(14.0)
                .gap(14.0)
                .children(fields)
                .child(rune::col().w_full().children(switches)),
        )
    }
}

/// A field with what it is for.
fn written(look: &Look, field: Field, edit: &TextEdit) -> El {
    let c = &look.colors;
    let mut input = TextField::new(look, field.key(), edit, field.title()).hint(field.hint());
    if field == Field::Command {
        input = input.mono();
    }
    let input = input
        .el(
            move |app: &mut App| edit_in(app, |it: &mut Actions| it.edit(field)),
            move |app: &mut App, _: &mut Tx| {
                app.in_dialog(|it: &mut Actions, app| {
                    let text: String = it.edit(field).text.chars().take(LONGEST).collect();
                    it.change(app, |action| *field.of(action) = text);
                    News::Some
                });
            },
            |_: &mut App, _: &mut Tx| {},
        )
        .w_full();
    let about = (!field.about().is_empty()).then(|| words(field.about(), style::META, c.quiet));
    rune::col()
        .w_full()
        .gap(5.0)
        .child(line(field.title(), style::LABEL, c.ink).a11y_hidden())
        .child(input)
        .children(about)
}

impl Dialog for Actions {
    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        let all = &app.settings.custom_actions;
        // With none there is nothing to go after.
        if all.is_empty() || all.get(self.at) == Some(&self.shown) {
            return News::None;
        }
        self.follow(app);
        News::Some
    }

    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let (wide, _) = cx.window_size();
        let add = Button::new(look, "actions/add", "Add action")
            .icon(&icons::PLUS)
            .off(app.settings.custom_actions.len() >= MOST)
            .on_press(Self::add)
            .el();
        let gone = (!app.settings.custom_actions.is_empty()).then(|| {
            IconButton::new(
                look,
                "actions/delete",
                &icons::TRASH_2,
                "Delete this action",
            )
            .on_press(Self::delete)
            .el()
        });
        let back = self.deleted.as_ref().map(|_| {
            Button::new(look, "actions/back", "Undo delete")
                .kind(Kind::Plain)
                .on_press(Self::put_back)
                .el()
        });
        Sheet::new(look, "actions", "Your Actions")
            .about("Commands of your own in the menu of files and folders.")
            .width(720.0)
            .flush()
            .body([maia_ui::hairline(look), self.body(app, wide >= NARROW)])
            .foot(
                [add].into_iter().chain(gone).chain(back).chain([
                    rune::spacer(),
                    Button::new(look, "actions/done", "Done")
                        .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                        .el(),
                ]),
            )
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}
