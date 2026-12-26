//! The keys of a command: which it has, new ones, and the alias that finds it in the palette.

use maia_config::Command;
use maia_config::keys::{Binding, Chord, write};
use maia_ui::{
    Button, Dialog as Sheet, IconButton, Kind, TextField, icons, key_caps, line, notice, style,
};
use rune::{Cx, El, Key, KeyEvent, Mods, TextEdit, Tx, WakeKey};

use crate::app::App;
use crate::dialog::{Dialog, News, edit_in};
use crate::keys::{bare, chord, of_mouse};

/// Seconds without another key after which the keys pressed are taken.
const PAUSE: f64 = 1.2;
const WAKE: WakeKey = WakeKey::new(32);
/// Keys pressed one after the other that a command can have. Nobody plays longer ones.
const MOST: usize = 4;
/// Letters in an alias.
const LONGEST: usize = 40;

/// What it is doing.
#[derive(Clone, Debug, PartialEq)]
enum State {
    /// Showing what there is.
    Shows,
    /// Listening for new keys: those pressed so far, and when the last was.
    Hears(Binding, f64),
    /// Asking about keys that another command has.
    Taken(Binding, Command),
}

/// The dialog about the keys of one command.
pub struct KeyEditor {
    command: Command,
    state: State,
    alias: TextEdit,
    wrong: String,
    names: bool,
}

impl KeyEditor {
    /// About `command`.
    pub fn new(app: &App, command: Command) -> Self {
        let alias = app.saved.aliases.get(command.info().id);
        let mut alias = TextEdit::new(alias.map_or("", String::as_str));
        alias.anchor = 0;
        alias.focus = alias.text.len();
        Self {
            command,
            state: State::Shows,
            alias,
            wrong: String::new(),
            names: false,
        }
    }

    /// The same, already listening for new keys.
    pub fn hearing(app: &App, command: Command) -> Self {
        Self {
            state: State::Hears(Vec::new(), 0.0),
            ..Self::new(app, command)
        }
    }

    /// The same, with the keyboard in the field for the alias.
    pub fn naming(app: &App, command: Command) -> Self {
        Self {
            names: true,
            ..Self::new(app, command)
        }
    }

    /// Whether every key is for it now, also those that Rune knows a use for.
    pub fn is_hearing(&self) -> bool {
        matches!(self.state, State::Hears(..))
    }

    /// Takes `chord`, pressed at `now`.
    pub fn hear(&mut self, chord: Chord, now: f64, tx: &mut Tx) {
        if let State::Hears(keys, at) = &mut self.state
            && keys.len() < MOST
        {
            keys.push(chord);
            *at = now;
            tx.wake_after_key(WAKE, std::time::Duration::from_secs_f64(PAUSE));
        }
    }

    /// Takes the keys pressed, unless another command has them.
    fn heard(&mut self, app: &mut App) {
        let State::Hears(keys, _) = std::mem::replace(&mut self.state, State::Shows) else {
            return;
        };
        if keys.is_empty() {
            return;
        }
        match app.keymap.owner(&keys, self.command) {
            Some(other) => self.state = State::Taken(keys, other),
            None => app.bind(self.command, &keys),
        }
    }

    /// Takes the alias that is typed. True when it can be that.
    fn name(&mut self, app: &mut App) -> bool {
        let alias: String = self.alias.text.trim().chars().take(LONGEST).collect();
        let id = self.command.info().id;
        let known = app.saved.aliases.get(id).cloned().unwrap_or_default();
        if known == alias {
            return true;
        }
        let taken =
            app.saved.aliases.iter().find(|(other, known)| {
                *other != id && known.to_lowercase() == alias.to_lowercase()
            });
        if let Some(other) = taken.and_then(|(other, _)| Command::from_id(other)) {
            self.wrong = format!("“{alias}” already finds “{}”", other.info().title);
            return false;
        }
        if alias.is_empty() {
            app.saved.aliases.remove(id);
        } else {
            app.saved.aliases.insert(id.to_owned(), alias);
        }
        app.keep_saved();
        true
    }

    fn done(app: &mut App, _: &mut Tx) {
        app.in_dialog(|it: &mut Self, app| {
            if it.name(app) {
                News::Close
            } else {
                News::Some
            }
        });
    }

    fn turn(app: &mut App, state: State) {
        app.in_dialog(|it: &mut Self, _| {
            it.state = state;
            News::Some
        });
    }

    fn known(&self, app: &App) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        let command = self.command;
        let bindings = app.keymap.bindings(command);
        let mut rows: Vec<El> = bindings
            .iter()
            .enumerate()
            .map(|(at, binding)| {
                let (gone, words) = (binding.clone(), write(binding));
                let remove = IconButton::new(
                    look,
                    format!("keys/remove/{at}"),
                    &icons::X,
                    format!("Remove {words}"),
                )
                .size(24.0)
                .on_press(move |app: &mut App, _: &mut Tx| app.unbind(command, &gone));
                rune::row()
                    .w_full()
                    .h(34.0)
                    .items_center()
                    .label(words)
                    .role("listitem")
                    .child(caps(app, binding))
                    .child(rune::spacer())
                    .child(remove.el())
            })
            .collect();
        if rows.is_empty() {
            rows.push(rune::row().h(34.0).items_center().child(line(
                "It has no keys",
                style::TEXT,
                c.quiet,
            )));
        }
        let add = Button::new(look, "keys/add", "Add Keys")
            .icon(&icons::PLUS)
            .on_press(|app: &mut App, _: &mut Tx| {
                Self::turn(app, State::Hears(Vec::new(), 0.0));
            })
            .el();
        rows.push(rune::row().pt(6.0).child(add));
        rows
    }

    fn hears(app: &App, keys: &Binding) -> El {
        let look = &app.look;
        let c = &look.colors;
        let now = if keys.is_empty() {
            line("Press the new keys", style::SECTION, c.accent_text)
        } else {
            caps(app, keys)
        };
        let hint = "Press several one after the other for a run of keys. \
                    Enter keeps them, Backspace starts again, Esc goes back.";
        rune::col()
            .key("keys/hears")
            .w_full()
            .px(20.0)
            .py(18.0)
            .gap(10.0)
            .items_center()
            .radius(look.corner(style::MENU))
            .fill(c.field)
            .role("status")
            .label("Press the new keys")
            .child(rune::row().h(24.0).items_center().child(now))
            .child(
                maia_ui::words(hint, style::META, c.quiet)
                    .max_w(320.0)
                    .align(rune::Align::Center),
            )
    }

    fn taken(&self, app: &App, keys: &Binding, other: Command) -> Vec<El> {
        let look = &app.look;
        let words = format!("{} already runs “{}”.", write(keys), other.info().title);
        let command = self.command;
        let choice = move |takes: bool| {
            let keys = keys.clone();
            move |app: &mut App, _: &mut Tx| {
                if takes {
                    app.unbind(other, &keys);
                }
                app.bind(command, &keys);
                Self::turn(app, State::Shows);
            }
        };
        vec![
            notice(look, &icons::KEYBOARD, look.colors.warn, words),
            rune::row()
                .gap(8.0)
                .child(
                    Button::new(look, "keys/replace", "Use Them Here Instead")
                        .kind(Kind::Main)
                        .on_press(choice(true))
                        .el(),
                )
                .child(
                    Button::new(look, "keys/both", "Use for Both")
                        .on_press(choice(false))
                        .el(),
                )
                .child(
                    Button::new(look, "keys/neither", "Cancel")
                        .kind(Kind::Quiet)
                        .on_press(|app: &mut App, _: &mut Tx| Self::turn(app, State::Shows))
                        .el(),
                ),
        ]
    }
}

/// `binding` as key caps, with a comma's room between the keys of a run.
pub fn caps(app: &App, binding: &Binding) -> El {
    let one = |chord: &Chord| key_caps(&app.look, &chord.parts());
    rune::row().gap(10.0).children(binding.iter().map(one))
}

impl App {
    /// Gives `command` the keys `binding` too.
    pub fn bind(&mut self, command: Command, binding: &Binding) {
        let mut all: Vec<Binding> = self.keymap.bindings(command).to_vec();
        if !all.contains(binding) {
            all.push(binding.clone());
        }
        self.set_keys(command, &all);
    }

    /// Takes the keys `binding` from `command`.
    pub fn unbind(&mut self, command: Command, binding: &Binding) {
        let mut all: Vec<Binding> = self.keymap.bindings(command).to_vec();
        all.retain(|known| known != binding);
        self.set_keys(command, &all);
    }

    /// Gives `command` the keys it came with.
    pub fn reset_keys(&mut self, command: Command) {
        if self.settings.hotkeys.remove(command.info().id).is_some() {
            self.keep_settings();
        }
    }

    fn set_keys(&mut self, command: Command, all: &[Binding]) {
        let info = command.info();
        let written: Vec<String> = all.iter().map(|binding| write(binding)).collect();
        if written == info.keys {
            self.settings.hotkeys.remove(info.id);
        } else {
            self.settings.hotkeys.insert(info.id.to_owned(), written);
        }
        self.keep_settings();
    }
}

impl Dialog for KeyEditor {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let info = self.command.info();
        let command = self.command;
        let sheet = Sheet::new(look, "keys", info.title)
            .about(info.about)
            .icon(crate::palette::sign(self.command))
            .width(440.0);
        let close = |app: &mut App, tx: &mut Tx| Self::done(app, tx);
        let body = match &self.state {
            State::Shows => {
                let mut body = vec![
                    rune::col()
                        .w_full()
                        .role("list")
                        .label("Keys")
                        .children(self.known(app)),
                ];
                let mut alias = TextField::new(look, "keys/alias", &self.alias, "Alias")
                    .hint("A short word that finds it")
                    .wrong(!self.wrong.is_empty());
                if self.names {
                    alias = alias.first();
                }
                let alias = alias.el(
                    |app: &mut App| edit_in(app, |it: &mut Self| &mut it.alias),
                    |app: &mut App, _: &mut Tx| {
                        if let Some(it) = app.dialog_as::<Self>() {
                            it.wrong.clear();
                        }
                    },
                    Self::done,
                );
                let wrong = (!self.wrong.is_empty())
                    .then(|| maia_ui::words(self.wrong.clone(), style::TEXT, c.danger));
                body.push(
                    rune::col()
                        .w_full()
                        .gap(6.0)
                        .child(line("Alias", style::LABEL, c.quiet))
                        .child(alias)
                        .children(wrong),
                );
                body
            }
            State::Hears(keys, _) => vec![Self::hears(app, keys)],
            State::Taken(keys, other) => self.taken(app, keys, *other),
        };
        let own = app.settings.hotkeys.contains_key(info.id);
        let reset = own.then(|| {
            Button::new(look, "keys/reset", "Reset Keys")
                .kind(Kind::Quiet)
                .on_press(move |app: &mut App, _: &mut Tx| app.reset_keys(command))
                .el()
        });
        let foot = matches!(self.state, State::Shows).then(|| {
            reset.into_iter().chain([
                rune::spacer(),
                Button::new(look, "keys/done", "Done")
                    .kind(Kind::Main)
                    .on_press(Self::done)
                    .el(),
            ])
        });
        sheet
            .body(body)
            .foot(foot.into_iter().flatten())
            .el(close)
            // The buttons of the mouse can be bound too.
            .on_button(|app: &mut App, button, tx: &mut Tx| {
                let Some(chord) = of_mouse(button, tx.mods()) else {
                    return false;
                };
                app.in_dialog(|it: &mut Self, _| {
                    if !it.is_hearing() {
                        return News::None;
                    }
                    it.hear(chord, tx.clock(), tx);
                    News::Some
                })
            })
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if matches!(self.state, State::Taken(..)) && event.key == Key::Escape {
            self.state = State::Shows;
            return News::Some;
        }
        let State::Hears(keys, _) = &mut self.state else {
            return News::None;
        };
        let alone = event.mods == Mods::default();
        match event.key {
            Key::Escape if alone => self.state = State::Shows,
            Key::Enter if alone && !keys.is_empty() => self.heard(app),
            Key::Backspace if alone && !keys.is_empty() => keys.clear(),
            _ => {
                if let Some(chord) = chord(event) {
                    self.hear(bare(chord, tx.key_base()), tx.clock(), tx);
                }
            }
        }
        News::Some
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let State::Hears(keys, at) = &self.state else {
            return News::None;
        };
        if keys.is_empty() {
            return News::None;
        }
        let left = at + PAUSE - tx.clock();
        if left > 0.0 {
            tx.wake_after_key(WAKE, std::time::Duration::from_secs_f64(left));
            return News::None;
        }
        self.heard(app);
        News::Some
    }
}
