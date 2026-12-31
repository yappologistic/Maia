//! "Try it": the small window with the keys of this person, and four things to do in it.
//!
//! Nothing of the real window is touched: a key is looked up in the keymap, and the command it is
//! for is done to the small window alone.

use maia_config::Command;
use maia_config::settings::CharKeyAction;
use maia_ui::{key_caps, line, live_text, style, words};
use rune::{El, Key, KeyEvent, LiveRegion, Mods, Tx};

use super::drawn::Shown;
use super::films::{self, Film, Player};
use super::little::{Done, Little, Sheet};
use super::parts;
use super::tour::{INSET, Tour};
use crate::app::App;
use crate::dialog::News;
use crate::keys::{self, Meaning, Pressed, caps};

/// The small window, which has the keyboard while one is at it.
pub const PLAY: &str = "tour/play";
/// How long nobody does anything until it is shown how it goes.
const PATIENCE: f64 = 5.0;

/// Something to do.
pub struct Task {
    pub name: &'static str,
    pub about: &'static str,
    /// The commands it takes, in this order.
    pub commands: &'static [Command],
    done: Done,
    film: &'static Film,
}

pub static TASKS: [Task; 4] = [
    Task {
        name: "Go to a folder",
        about: "Type a few letters of its name, then Enter",
        commands: &[Command::GoTo],
        done: Done::Went,
        film: &films::GO_TO,
    },
    Task {
        name: "Run a command by its name",
        about: "Every command there is can be found so",
        commands: &[Command::Palette],
        done: Done::Ran,
        film: &films::PALETTE,
    },
    Task {
        name: "Copy a file across",
        about: "Open a second panel, then copy to the other one",
        commands: &[Command::SplitRight, Command::CopyToOther],
        done: Done::Copied,
        film: &films::BESIDE,
    },
    Task {
        name: "Look inside a file",
        about: "What is in it stands beside the list",
        commands: &[Command::ToggleInspector],
        done: Done::Looked,
        film: &films::INSIDE,
    },
];

/// What was pressed in the small window, or beside it.
#[derive(Clone, Copy, Debug)]
pub enum Hit {
    /// A place in the sidebar.
    Place(&'static str),
    /// The field over them.
    Field,
    /// An item of a panel.
    Row(usize, usize),
    /// The way back of a panel.
    Back(usize),
    /// Something that was found.
    Found(usize),
    Undo,
    /// One of the things to do: its next step is done.
    Task(usize),
}

/// `el`, at which a press does something in the small window. It is no stop for Tab, since the
/// keyboard is in the window as a whole.
pub fn answers(el: El, hit: Hit) -> El {
    el.focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.in_dialog(|it: &mut Tour, app| {
                it.practice.press(hit, app, tx);
                News::Some
            });
        })
}

/// The small window as a person has it, and what was done in it.
#[derive(Debug)]
pub struct Practice {
    pub little: Little,
    pub done: [bool; TASKS.len()],
    pressed: Pressed,
    /// How it goes, for who does nothing.
    film: Option<Player>,
    /// Whether nobody has to be shown any more: they have begun, or it was shown a few times.
    has_begun: bool,
    /// The item that was pressed last, and in which folder.
    pressed_on: Option<(&'static str, String)>,
    /// Whether it has the keyboard, which is given to it as one comes to it.
    pub has_keys: bool,
    /// When that begins, on the clock of the window.
    due: Option<f64>,
}

impl Practice {
    pub fn new() -> Self {
        Self {
            little: Little::new("Pictures").on("lake.jpg"),
            done: [false; TASKS.len()],
            pressed: Pressed::default(),
            film: None,
            has_begun: false,
            pressed_on: None,
            has_keys: true,
            due: None,
        }
    }

    pub fn is_all_done(&self) -> bool {
        self.done.iter().all(|done| *done)
    }

    /// Whether it is shown how it goes.
    pub fn is_shown(&self) -> bool {
        self.film.is_some()
    }

    /// Shows how the first thing that is not done yet goes.
    pub fn show(&mut self) {
        let next = self.done.iter().position(|done| !done);
        self.film = next
            .and_then(|at| TASKS.get(at))
            .map(|task| Player::new(task.film));
    }

    /// The same after so many acts, where it waits until somebody is at it.
    #[cfg(any(test, feature = "pictures"))]
    pub fn show_at(&mut self, acts: usize) {
        self.film = TASKS.first().map(|task| Player::paused(task.film, acts));
        self.has_begun = true;
    }

    /// Somebody begins: what was shown goes away, and does not come back over what they do. True
    /// when something was shown.
    pub fn begin(&mut self) -> bool {
        (self.has_begun, self.due) = (true, None);
        self.film.take().is_some()
    }

    /// The hand is over it at `clock`: what was shown goes away, and waits as long as before.
    pub fn stir(&mut self, clock: f64) -> bool {
        self.due = Some(clock + PATIENCE).filter(|_| !self.has_begun);
        self.film.take().is_some()
    }

    fn did(&mut self, done: Option<Done>) {
        let place = TASKS.iter().position(|task| Some(task.done) == done);
        if let Some(did) = place.and_then(|at| self.done.get_mut(at)) {
            *did = true;
        }
    }

    pub fn run(&mut self, command: Command) {
        let done = self.little.run(command);
        self.did(done);
    }

    /// What a key does here. False for one that is not for the small window.
    pub fn key(&mut self, app: &App, event: &KeyEvent, tx: &mut Tx) -> bool {
        // Tab leads on, and Escape out once nothing is open here.
        if event.key == Key::Tab {
            return false;
        }
        self.begin();
        if event.key == Key::Escape {
            let was = !self.pressed.so_far().is_empty();
            self.pressed = Pressed::default();
            return self.little.close() || was;
        }
        let is_known = self.goes(event) || self.types(app, event) || self.commands(app, event, tx);
        if is_known {
            tx.announce(self.heard(), LiveRegion::Polite);
        }
        is_known
    }

    /// The keys that go from one item to another and take one.
    fn goes(&mut self, event: &KeyEvent) -> bool {
        if event.mods != Mods::default() {
            return false;
        }
        let is_open = self.little.over.is_some();
        match event.key {
            Key::Up => self.little.step(-1),
            Key::Down => self.little.step(1),
            Key::Home => self.little.step(isize::MIN),
            Key::End => self.little.step(isize::MAX),
            Key::Enter if is_open => {
                let at = self.little.over.as_ref().map_or(0, |over| over.at);
                let done = self.little.take(at);
                self.did(done);
            }
            Key::Backspace if is_open => self.little.rub(),
            _ => return false,
        }
        let looks = self.little.looks().filter(|_| !is_open);
        self.did(looks);
        true
    }

    /// Letters: for the field that is open, or for the first item called so, as in the real one.
    fn types(&mut self, app: &App, event: &KeyEvent) -> bool {
        let Key::Text(text) = &event.key else {
            return false;
        };
        let types = app.settings.char_key_action != CharKeyAction::TriggerHotkey;
        let is_free = self.little.over.is_some() || (types && text != " ");
        let is_text = keys::types(event.mods) && is_free;
        if is_text {
            self.little.write(text);
        }
        is_text
    }

    /// The keys that this person has for commands.
    fn commands(&mut self, app: &App, event: &KeyEvent, tx: &Tx) -> bool {
        let Some(chord) = keys::chord(event) else {
            return false;
        };
        let chord = if self.pressed.so_far().is_empty() {
            keys::known(&app.keymap, chord, tx.key_base())
        } else {
            keys::bare(chord, tx.key_base())
        };
        match self.pressed.press(&app.keymap, chord, tx.clock()) {
            Meaning::Run(command) => self.run(command),
            Meaning::Start => {}
            Meaning::Nothing => return false,
        }
        true
    }

    fn press(&mut self, hit: Hit, app: &App, tx: &mut Tx) {
        self.begin();
        tx.focus(PLAY, false);
        match hit {
            Hit::Place(name) => {
                self.little.close();
                self.little.go(name);
            }
            Hit::Field => self.run(Command::GoTo),
            Hit::Row(panel, at) => self.press_row(panel, at, app, tx.press_clicks()),
            Hit::Back(panel) => {
                self.little.active = panel;
                self.run(Command::Back);
            }
            Hit::Found(at) => {
                let done = self.little.take(at);
                self.did(done);
            }
            Hit::Undo => self.run(Command::Undo),
            Hit::Task(at) => self.help(at),
        }
        tx.announce(self.heard(), LiveRegion::Polite);
    }

    /// A press at an item, which opens it with one or two as this person has chosen.
    fn press_row(&mut self, panel: usize, at: usize, app: &App, clicks: u32) {
        if self.little.close() {
            return;
        }
        let set = &app.settings;
        let on = self.little.panels.get(panel).and_then(|panel| {
            let items = self.little.items(panel);
            Some((panel.at, items.get(at)?.name.clone()))
        });
        // The second of two is on something else where the first opened a folder.
        let is_other = clicks == 2 && on != self.pressed_on;
        self.pressed_on = on;
        if is_other {
            return;
        }
        if clicks != 2 {
            self.little.point(panel, at);
        }
        let is_folder = self.little.chosen().is_some_and(|item| item.is_folder);
        let with_one = set.single_click && (is_folder || !set.single_click_folders_only);
        if with_one != (clicks == 2) {
            self.run(Command::Activate);
        }
        let looks = self.little.looks();
        self.did(looks);
    }

    /// Does the next step of the thing to do `at`, for who has no keyboard at hand.
    fn help(&mut self, at: usize) {
        self.little.close();
        let Some(task) = TASKS.get(at) else { return };
        let is_split = self.little.panels.len() > 1;
        let command = match task.done {
            Done::Copied if is_split => Command::CopyToOther,
            Done::Looked => {
                self.little.inside = false;
                let is_file = |it: &Little| it.chosen().is_some_and(|item| !item.is_folder);
                if !is_file(&self.little) {
                    let count = self
                        .little
                        .panel()
                        .map_or(0, |it| self.little.items(it).len());
                    // The files stand after the folders.
                    self.little.step(isize::try_from(count).unwrap_or(0));
                }
                if !is_file(&self.little) {
                    self.little.go("Camera");
                }
                Command::ToggleInspector
            }
            _ => task.commands.first().copied().unwrap_or(Command::GoTo),
        };
        self.run(command);
    }

    /// What there is now, for who does not see it.
    pub fn heard(&self) -> String {
        if let Some(over) = &self.little.over {
            let found = self.little.found();
            let what = match over.what {
                Sheet::GoTo => "Go To",
                Sheet::Palette => "Command Palette",
                Sheet::Menu => "Menu",
            };
            return match found.get(over.at) {
                Some(one) => format!("{what}: {}, {} of {}", one.name(), over.at + 1, found.len()),
                None => format!("{what}: nothing is called that here"),
            };
        }
        if let Some((words, _)) = &self.little.says {
            return words.clone();
        }
        let at = self.little.panel().map_or("", |panel| panel.at);
        match self.little.chosen() {
            Some(item) => format!("{}, in {at}", item.name),
            None => format!("{at} is empty"),
        }
    }

    /// Goes on by itself; true when there is something else to see. `since` it is shown.
    pub fn go_on(&mut self, still: bool, clock: f64) -> bool {
        let mut went = false;
        if let Some(command) = self.pressed.alone(clock) {
            self.run(command);
            went = true;
        }
        went |= self.pressed.forget(clock);
        if let Some(film) = &mut self.film {
            went |= film.go_on(still, clock);
            if film.is_over() {
                (self.film, self.has_begun) = (None, true);
            }
            return went;
        }
        if still || self.has_begun || self.is_all_done() || self.little.over.is_some() {
            self.due = None;
        } else if clock >= *self.due.get_or_insert(clock + PATIENCE) {
            self.due = None;
            self.show();
            went = true;
        }
        went
    }

    /// When it goes on by itself.
    pub fn next(&self) -> Option<f64> {
        let film = self.film.as_ref().and_then(Player::due);
        let all = [film, self.due, self.pressed.due()];
        all.into_iter().flatten().reduce(f64::min)
    }

    /// The small window in `room`.
    pub fn el(&self, app: &App, room: [f32; 2]) -> El {
        let look = &app.look;
        let play = rune::el()
            .key(PLAY)
            .size(room[0], room[1])
            .radius(look.corner(style::SHEET))
            .focusable(true)
            .focus_ring(2.0, 3.0, look.ring())
            .focus_ring_always()
            .role("application")
            .label("A small Maia to try the keys in")
            .on_focus_within_change(|app: &mut App, has_keys, _: &mut Tx| {
                app.in_dialog(|it: &mut Tour, _| {
                    it.practice.has_keys = has_keys;
                    News::Some
                });
            })
            .on_pointer_move_local(|app: &mut App, _, tx: &mut Tx| {
                let clock = tx.clock();
                if !app.in_dialog(|it: &mut Tour, _| News::when(it.practice.stir(clock))) {
                    tx.live_only();
                }
            });
        let live = Shown {
            app,
            it: &self.little,
            room,
            pointer: None,
            is_live: true,
        };
        play.child(match &self.film {
            // A press is for the small window again, and only ends what is shown over it.
            Some(film) => rune::el()
                .size(room[0], room[1])
                .focusable(false)
                .a11y_hidden()
                .on_press(|_: &mut App, _: &mut Tx| {})
                .on_pressing_change(|app: &mut App, _, tx: &mut Tx| {
                    tx.focus(PLAY, false);
                    app.in_dialog(|it: &mut Tour, _| News::when(it.practice.begin()));
                })
                .child(film.el(app, room, true)),
            None => live.el(),
        })
    }

    /// What is said under it.
    pub fn told(&self, app: &App) -> El {
        let words = if self.is_shown() {
            "This is how it goes. Press a key to take over"
        } else if self.is_all_done() {
            "That is most of it. The rest works the same way"
        } else if self.has_keys {
            "Your keys work here. None of the files are yours"
        } else {
            "Press the small window, and your keys work in it"
        };
        let look = &app.look;
        let said = rune::row()
            .h(24.0)
            .px(10.0)
            .items_center()
            .radius(look.corner(12.0))
            .child(live_text(words, style::TEXT, look.colors.quiet));
        // On a ground of its own where there is ink, which goes around it then.
        if self.is_all_done() {
            said.fill(parts::ground(look))
        } else {
            said
        }
    }

    /// The things to do, each `wide`.
    pub fn tasks(&self, app: &App, wide: f32) -> impl Iterator<Item = El> {
        TASKS
            .iter()
            .zip(self.done)
            .enumerate()
            .map(move |(at, (task, done))| Self::task(app, at, task, done).w(wide))
    }

    fn task(app: &App, at: usize, task: &Task, done: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let keys = task
            .commands
            .iter()
            .map(|command| caps(&app.keymap, *command));
        let keys: Vec<_> = keys.filter(|keys| !keys.is_empty()).collect();
        let keys = (!keys.is_empty()).then(|| {
            let mut row = rune::row().mt(5.0).gap(6.0).items_center().flex_wrap();
            for (at, keys) in keys.iter().enumerate() {
                if at > 0 {
                    row = row.child(line("then", style::META, c.quiet).a11y_hidden());
                }
                row = row.child(key_caps(look, keys));
            }
            row
        });
        let said = rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(line(task.name, look.label(), c.ink))
            .child(words(task.about, style::META, c.quiet))
            .children(keys);
        let row = rune::row()
            .key(format!("tour/task/{at}"))
            .px(INSET)
            .py(9.0)
            .gap(12.0)
            .radius(look.corner(style::MENU))
            .role("checkbox")
            .checked(done)
            .label(format!("{}. {}", task.name, task.about))
            .child(parts::done(app, done))
            .child(said);
        let row = look.answers(row, None);
        row.on_press(move |app: &mut App, tx: &mut Tx| {
            app.in_dialog(|it: &mut Tour, app| {
                it.practice.press(Hit::Task(at), app, tx);
                News::Some
            });
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::welcome::films::Act;

    #[test]
    fn each_film_does_what_it_shows_how_to_do() {
        for task in &TASKS {
            let mut little = (task.film.start)();
            let mut done = None;
            for (_, act) in task.film.acts {
                done = done.or(match act {
                    Act::Run(command) => little.run(*command),
                    Act::Type(letters) => {
                        little.write(letters);
                        None
                    }
                    Act::Take => little.take(0),
                    _ => None,
                });
            }
            assert_eq!(done, Some(task.done), "{}", task.name);
        }
    }
}
