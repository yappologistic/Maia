//! Short films of Maia at work. A film is a list of what somebody does in the small window, and it
//! is done there as a person would do it, so a film shows nothing that is not so.

use maia_config::Command;
use maia_ui::{icons, key_caps, line, style};
use rune::{El, Icon};

use super::drawn::Shown;
use super::little::Little;
use crate::app::App;
use crate::keys::caps;

/// How often a film is played before it rests.
const ROUNDS: usize = 3;
/// How long its end can be looked at.
const END: f64 = 2.8;

/// Something that is done in a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// The keys of a command.
    Run(Command),
    /// A letter.
    Type(&'static str),
    /// Enter, for what was found.
    Take,
    /// The pointer goes to an item.
    Point(&'static str),
    /// A press there, which chooses it.
    Press,
    /// A press there, which opens it.
    Open,
    /// The button is let go.
    Release,
}

/// Something to look at.
#[derive(Debug)]
pub struct Film {
    pub start: fn() -> Little,
    /// What is done, each after so many seconds.
    pub acts: &'static [(f64, Act)],
    /// After how many of them the most is told, for a window in which nothing moves.
    pub tells: usize,
}

/// A film that is being played.
#[derive(Debug)]
pub struct Player {
    film: &'static Film,
    /// How many acts are done.
    at: usize,
    /// How often it was played to its end.
    rounds: usize,
    /// When the next act comes, on the clock of the window.
    due: Option<f64>,
    pub now: Little,
    hand: Option<(&'static str, bool)>,
    /// The command whose keys were pressed last.
    pressed: Option<Command>,
}

impl Player {
    /// `film` from its beginning.
    pub fn new(film: &'static Film) -> Self {
        Self {
            film,
            at: 0,
            rounds: 0,
            due: None,
            now: (film.start)(),
            hand: None,
            pressed: None,
        }
    }

    /// `film` after so many acts, where it stays.
    #[cfg(any(test, feature = "pictures"))]
    pub fn at(film: &'static Film, acts: usize) -> Self {
        let mut it = Self::new(film);
        it.wind(acts);
        it.rounds = ROUNDS;
        it
    }

    /// The same, not at its end: it goes on, but not before long.
    #[cfg(any(test, feature = "pictures"))]
    pub fn paused(film: &'static Film, acts: usize) -> Self {
        let mut it = Self::at(film, acts);
        (it.rounds, it.due) = (0, Some(f64::from(u32::MAX)));
        it
    }

    /// The same when nothing moves.
    #[cfg(any(test, feature = "pictures"))]
    pub fn still(film: &'static Film) -> Self {
        Self::at(film, film.tells)
    }

    pub fn shows(&self, film: &'static Film) -> bool {
        std::ptr::eq(self.film, film)
    }

    /// Whether it has come to rest.
    pub fn is_over(&self) -> bool {
        self.rounds >= ROUNDS
    }

    /// When it goes on by itself.
    pub fn due(&self) -> Option<f64> {
        self.due.filter(|_| !self.is_over())
    }

    fn wind(&mut self, acts: usize) {
        let hidden = self.now.hidden;
        self.now = (self.film.start)();
        self.now.show_hidden(self.now.hidden || hidden);
        (self.at, self.hand, self.pressed) = (0, None, None);
        while self.at < acts && self.act() {}
    }

    /// Does what comes next. False at the end.
    fn act(&mut self) -> bool {
        let Some((_, act)) = self.film.acts.get(self.at) else {
            return false;
        };
        self.at += 1;
        match *act {
            Act::Run(command) => {
                self.pressed = Some(command);
                self.now.run(command);
            }
            Act::Type(letters) => self.now.write(letters),
            Act::Take => {
                let at = self.now.over.as_ref().map_or(0, |over| over.at);
                self.now.take(at);
            }
            Act::Point(name) => self.hand = Some((name, false)),
            Act::Press | Act::Open => {
                if let Some((name, presses)) = &mut self.hand {
                    *presses = true;
                    self.now = self.now.clone().on(name);
                }
                if *act == Act::Open {
                    self.now.run(Command::Activate);
                }
            }
            Act::Release => {
                if let Some((_, presses)) = &mut self.hand {
                    *presses = false;
                }
            }
        }
        true
    }

    /// Goes on when it is time; true when there is something else to see. It rests where the most
    /// is told.
    pub fn go_on(&mut self, still: bool, clock: f64) -> bool {
        if self.is_over() || self.film.acts.is_empty() {
            return false;
        }
        if still {
            self.rounds = ROUNDS;
            self.wind(self.film.tells);
            return true;
        }
        let wait = |at: usize| self.film.acts.get(at).map_or(END, |(wait, _)| *wait);
        let due = *self.due.get_or_insert(clock + wait(self.at));
        if clock < due {
            return false;
        }
        if !self.act() {
            self.rounds += 1;
            self.wind(if self.is_over() { self.film.tells } else { 0 });
        }
        let wait = self.film.acts.get(self.at).map_or(END, |(wait, _)| *wait);
        self.due = Some(clock + wait);
        true
    }

    /// The small window in `room`, and at its foot what is pressed as it happens. That hangs
    /// over the lower edge where nothing `is_under` it.
    pub fn el(&self, app: &App, room: [f32; 2], is_under: bool) -> El {
        let row = |name: &str| {
            let panel = self.now.panel()?;
            let items = self.now.items(panel);
            items.iter().position(|item| item.name == name)
        };
        let pointer = self
            .hand
            .and_then(|(name, presses)| Some((row(name)?, presses)));
        let shown = Shown {
            app,
            it: &self.now,
            room,
            pointer,
            is_live: false,
        };
        rune::el()
            .size(room[0], room[1])
            .child(shown.el())
            .children(self.pressed.map(|command| told(app, command, is_under)))
    }
}

/// The keys of `command` with its name, at the lower edge of what they are pressed in.
fn told(app: &App, command: Command, is_under: bool) -> El {
    let look = &app.look;
    let keys = caps(&app.keymap, command);
    let keys = (!keys.is_empty()).then(|| key_caps(look, &keys));
    let row = rune::row()
        .h(34.0)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .children(keys)
        .child(line(command.info().title, style::LABEL, look.colors.ink));
    rune::row()
        .key(format!("film/{command:?}"))
        .pin(
            Some(0.0),
            None,
            Some(0.0),
            Some(if is_under { 12.0 } else { -17.0 }),
        )
        .justify_center()
        .inert()
        .a11y_hidden()
        .child(look.float(row, style::MENU))
}

/// A project with its code beside it: all the colours of a theme at once.
pub static LOOK: Film = Film {
    start: || {
        let mut it = Little::new("lamp").on("main.rs");
        it.inside = true;
        it
    },
    acts: &[],
    tells: 0,
};

fn home() -> Little {
    Little::new("Home")
}

/// A folder and a picture, opened with two clicks each.
pub static TWO_CLICKS: Film = Film {
    start: home,
    acts: &[
        (0.8, Act::Point("Pictures")),
        (0.7, Act::Press),
        (0.18, Act::Release),
        (0.18, Act::Open),
        (0.3, Act::Release),
        (1.0, Act::Point("lake.jpg")),
        (0.7, Act::Press),
        (0.3, Act::Release),
    ],
    tells: 2,
};

/// The same with one.
pub static ONE_CLICK: Film = Film {
    start: home,
    acts: &[
        (0.8, Act::Point("Pictures")),
        (0.7, Act::Open),
        (0.3, Act::Release),
        (1.0, Act::Point("lake.jpg")),
        (0.7, Act::Open),
        (0.3, Act::Release),
    ],
    tells: 5,
};

/// The same where one is enough for folders only.
pub static ONE_FOR_FOLDERS: Film = Film {
    start: home,
    acts: &[
        (0.8, Act::Point("Pictures")),
        (0.7, Act::Open),
        (0.3, Act::Release),
        (1.0, Act::Point("lake.jpg")),
        (0.7, Act::Press),
        (0.3, Act::Release),
    ],
    tells: 5,
};

/// Go To: a few letters, and there one is.
pub static GO_TO: Film = Film {
    start: home,
    acts: &[
        (1.0, Act::Run(Command::GoTo)),
        (0.8, Act::Type("h")),
        (0.3, Act::Type("o")),
        (0.3, Act::Type("l")),
        (1.1, Act::Take),
    ],
    tells: 3,
};

fn pictures() -> Little {
    Little::new("Pictures").on("lake.jpg")
}

/// The palette: a command by its name.
pub static PALETTE: Film = Film {
    start: pictures,
    acts: &[
        (1.0, Act::Run(Command::Palette)),
        (0.8, Act::Type("d")),
        (0.3, Act::Type("u")),
        (0.3, Act::Type("p")),
        (1.1, Act::Take),
    ],
    tells: 3,
};

/// Two folders beside each other, and one copy across.
pub static BESIDE: Film = Film {
    start: || Little::new("Camera"),
    acts: &[
        (1.0, Act::Run(Command::SplitRight)),
        (1.6, Act::Run(Command::CopyToOther)),
    ],
    tells: 2,
};

/// What is in a file, beside the list.
pub static INSIDE: Film = Film {
    start: || Little::new("Norway").on("ferry.jpg"),
    acts: &[
        (1.0, Act::Run(Command::ToggleInspector)),
        (1.8, Act::Point("route.md")),
        (0.5, Act::Press),
        (0.3, Act::Release),
        (1.6, Act::Point("costs.csv")),
        (0.5, Act::Press),
        (0.3, Act::Release),
    ],
    tells: 1,
};

/// A repository, and what is in the files that changed.
pub static GIT: Film = Film {
    start: || {
        let mut it = Little::new("lamp").on("main.rs");
        it.inside = true;
        it
    },
    acts: &[
        (1.4, Act::Point("src")),
        (0.7, Act::Open),
        (0.3, Act::Release),
        (1.8, Act::Run(Command::Up)),
    ],
    tells: 0,
};

/// A menu that is typed in.
pub static MENU: Film = Film {
    start: pictures,
    acts: &[
        (1.0, Act::Run(Command::ContextMenu)),
        (1.4, Act::Type("c")),
        (0.3, Act::Type("o")),
        (0.3, Act::Type("m")),
        (1.2, Act::Take),
    ],
    tells: 4,
};

/// A second tab, and a second panel beside it.
pub static TABS: Film = Film {
    start: home,
    acts: &[
        (1.0, Act::Run(Command::NewTab)),
        (1.0, Act::Point("Music")),
        (0.5, Act::Open),
        (0.3, Act::Release),
        (1.3, Act::Run(Command::SplitRight)),
    ],
    tells: 5,
};

/// Something thrown away, and back again.
pub static UNDO: Film = Film {
    start: pictures,
    acts: &[
        (1.2, Act::Run(Command::Trash)),
        (1.8, Act::Run(Command::Undo)),
    ],
    tells: 1,
};

/// Something more to find, by its sign.
pub struct More {
    pub icon: &'static Icon,
    pub name: &'static str,
    pub about: &'static str,
    pub film: &'static Film,
}

pub static MORE: [More; 4] = [
    More {
        icon: &icons::GIT_BRANCH,
        name: "Git where your files are",
        about: "What is new and what changed stands in the list",
        film: &GIT,
    },
    More {
        icon: &icons::ELLIPSIS,
        name: "Menus you can type in",
        about: "Open one and type what you want",
        film: &MENU,
    },
    More {
        icon: &icons::COLUMNS_2,
        name: "Tabs and layouts",
        about: "Arrange panels, and keep that as a layout",
        film: &TABS,
    },
    More {
        icon: &icons::UNDO_2,
        name: "Undo for files",
        about: "Also for what was moved, renamed or thrown away",
        film: &UNDO,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = &'static Film> {
        let others = [
            &LOOK,
            &TWO_CLICKS,
            &ONE_CLICK,
            &ONE_FOR_FOLDERS,
            &GO_TO,
            &PALETTE,
            &BESIDE,
            &INSIDE,
        ];
        others.into_iter().chain(MORE.iter().map(|more| more.film))
    }

    #[test]
    fn what_a_film_points_at_is_there() {
        for film in all() {
            let mut player = Player::new(film);
            for (_, act) in film.acts {
                if let Act::Point(name) = act {
                    let panel = player.now.panel().unwrap();
                    let items = player.now.items(panel);
                    assert!(items.iter().any(|item| item.name == *name), "{name}");
                }
                assert!(player.act());
            }
            assert!(film.tells <= film.acts.len());
        }
    }

    #[test]
    fn a_film_plays_a_few_times_and_rests_where_the_most_is_told() {
        for film in all().filter(|film| !film.acts.is_empty()) {
            let mut player = Player::new(film);
            let (mut clock, mut begins) = (0.0, 0);
            player.go_on(false, clock);
            while let Some(due) = player.due() {
                clock = due;
                begins += usize::from(player.at == 0);
                assert!(player.go_on(false, clock));
                assert!(clock < 60.0, "it ends");
            }
            assert_eq!(begins, ROUNDS);
            assert_eq!(player.now, Player::still(film).now);
            assert!(!player.go_on(false, clock + 100.0));
        }
    }

    #[test]
    fn where_nothing_moves_a_film_is_at_its_rest_at_once() {
        let mut player = Player::new(&GO_TO);
        assert!(player.go_on(true, 0.0));
        assert_eq!(player.now, Player::still(&GO_TO).now);
        assert_eq!(player.due(), None);
    }
}
