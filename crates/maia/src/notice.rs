//! What is said at the foot of the window and goes away by itself.

use maia_config::Command;
use maia_ui::{Button, Kind, dot, line, style};
use rune::{El, Transition, Tx, WakeKey};

use crate::app::App;

const NOTICES: WakeKey = WakeKey::new(3);
/// Seconds one stays, and one that offers something.
const SHORT: f64 = 4.0;
const LONG: f64 = 9.0;
/// Kept on screen at once.
const MOST: usize = 3;

/// How much it matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// It was done.
    #[default]
    Plain,
    /// Something did not work.
    Wrong,
}

/// Something that was said.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// Its own number.
    pub id: u64,
    /// The words.
    pub words: String,
    /// How much it matters.
    pub tone: Tone,
    /// What can be done about it: the words on the button, and the command.
    pub offer: Option<(String, Command)>,
    /// The program it says is missing, when Maia knows how that is installed.
    pub missing: Option<&'static str>,
    /// When it goes, on the window's clock; not known until it is on screen.
    until: Option<f64>,
}

/// What is on screen now.
#[derive(Debug, Default)]
pub struct Notices {
    list: Vec<Notice>,
    last: u64,
}

impl Notices {
    /// Says `words`.
    pub fn say(&mut self, words: impl Into<String>) {
        self.add(words.into(), Tone::Plain, None);
    }

    /// Says what did not work.
    pub fn complain(&mut self, words: impl Into<String>) {
        self.add(words.into(), Tone::Wrong, None);
    }

    /// Says `words` and offers `command` on a button that says `label`.
    pub fn offer(&mut self, words: impl Into<String>, label: &str, command: Command) {
        self.add(words.into(), Tone::Plain, Some((label.to_owned(), command)));
    }

    fn add(&mut self, words: String, tone: Tone, offer: Option<(String, Command)>) {
        // The same thing twice in a row is said once, for longer.
        self.list.retain(|notice| notice.words != words);
        self.last += 1;
        let missing = if offer.is_none() {
            maia_desktop::needs::program_in(&words)
        } else {
            None
        };
        self.list.push(Notice {
            id: self.last,
            missing,
            words,
            tone,
            offer,
            until: None,
        });
        if self.list.len() > MOST {
            self.list.remove(0);
        }
    }

    /// Takes away what says `words`, which is no longer news.
    pub fn take_back(&mut self, words: &str) {
        self.list.retain(|notice| notice.words != words);
    }

    /// Takes away what offers `command`, which would do something else by now.
    pub fn forget_offers(&mut self, command: Command) {
        let is_it = |notice: &Notice| matches!(notice.offer, Some((_, of)) if of == command);
        self.list.retain(|notice| !is_it(notice));
    }

    /// Takes the one with this number away.
    pub fn close(&mut self, id: u64) {
        self.list.retain(|notice| notice.id != id);
    }

    /// What is on screen, the newest last.
    pub fn all(&self) -> &[Notice] {
        &self.list
    }

    /// Takes away those whose time has come, and asks to be called again for the next.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let gone = self.age(tx.clock());
        if let Some(next) = self
            .list
            .iter()
            .filter_map(|notice| notice.until)
            .reduce(f64::min)
        {
            tx.wake_at_key(NOTICES, next);
        }
        gone
    }

    fn age(&mut self, now: f64) -> bool {
        let before = self.list.len();
        for notice in &mut self.list {
            let stays = match notice {
                Notice {
                    offer: None,
                    missing: None,
                    tone: Tone::Plain,
                    ..
                } => SHORT,
                _ => LONG,
            };
            notice.until.get_or_insert(now + stays);
        }
        self.list
            .retain(|notice| notice.until.is_none_or(|until| until > now));
        self.list.len() != before
    }
}

/// What is said at the foot of the window.
pub fn view(app: &App) -> El {
    let look = &app.look;
    let c = &look.colors;
    let all = app.notices.all().iter().map(|notice| {
        let id = notice.id;
        let mark = (notice.tone == Tone::Wrong).then(|| dot(c.danger, 8.0));
        let button = notice.offer.as_ref().map(|(label, command)| {
            let command = *command;
            Button::new(look, format!("offer/{id}"), label.clone())
                .kind(Kind::Quiet)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.notices.close(id);
                    app.run(command, tx);
                })
                .el()
        });
        let button = button.or_else(|| {
            let program = notice.missing?;
            let label = "How to Install";
            let button = Button::new(look, format!("offer/{id}"), label);
            let button = button.kind(Kind::Quiet);
            Some(
                button
                    .on_press(move |app: &mut App, _: &mut Tx| {
                        app.notices.close(id);
                        app.show_missing(program);
                    })
                    .el(),
            )
        });
        let pad = if button.is_some() { 5.0 } else { 14.0 };
        let row = rune::row()
            .key(format!("notice/{id}"))
            .h(40.0)
            .pl(14.0)
            .pr(pad)
            .gap(10.0)
            .items_center()
            .max_w(520.0)
            .role("status")
            .motion(look.calm())
            .transition(if look.still {
                Transition::none()
            } else {
                Transition::opacity().combined(Transition::offset(0.0, 10.0))
            })
            .children(mark)
            .child(
                line(notice.words.clone(), style::TEXT, c.ink)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            )
            .children(button);
        look.float(row, style::MENU)
    });
    rune::col()
        .key("notices")
        .pin(Some(0.0), None, Some(0.0), Some(style::FOOT + 22.0))
        .items_center()
        .gap(8.0)
        .children(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_goes_by_itself_and_an_offer_stays_longer() {
        let mut notices = Notices::default();
        notices.say("Done");
        notices.offer("Moved 3 items to the trash", "Undo", Command::Undo);
        assert!(!notices.age(100.0));
        assert!(!notices.age(100.0 + SHORT - 0.1));
        assert!(notices.age(100.0 + SHORT));
        assert_eq!(notices.all().len(), 1);
        assert!(notices.age(100.0 + LONG));
        assert_eq!(notices.all(), []);
    }

    #[test]
    fn saying_it_again_does_not_pile_up() {
        let mut notices = Notices::default();
        for _ in 0..5 {
            notices.say("Nothing to undo");
        }
        assert_eq!(notices.all().len(), 1);
        for n in 0..9 {
            notices.say(n.to_string());
        }
        assert_eq!(notices.all().len(), MOST);
        let id = notices.all()[0].id;
        notices.close(id);
        assert_eq!(notices.all().len(), MOST - 1);
    }
}
