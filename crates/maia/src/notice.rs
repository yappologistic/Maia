//! What is said at the foot of the window and goes away by itself.

use maia_config::Command;
use maia_ui::{Button, IconButton, Look, Whence, dot, icons, style, words};
use rune::{Color, Easing, El, LoopSpec, TextStyle, Tx, WakeKey};

use crate::app::App;
use crate::frame::Rect;
use crate::keys;

const NOTICES: WakeKey = WakeKey::new(3);
/// Seconds one stays, and one that offers something.
const SHORT: f64 = 4.0;
const LONG: f64 = 9.0;
/// The same for one that nobody waits for, since it is about nothing that was just done.
const LONGER: f64 = 30.0;
/// Kept on screen at once.
const MOST: usize = 3;
/// Kept until they can be read.
const WAITING: usize = 6;
/// Files narrower than this leave it the whole window.
const ROOM: f32 = 400.0;
/// The width of each in the manner of Windows, where there is room.
const WIDE: f32 = 440.0;

/// How much it matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Something worth to know.
    #[default]
    Plain,
    /// What was asked for is done.
    Done,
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
    /// It came by itself, and stays for whoever looks up only later.
    uncalled: bool,
    /// When it goes, on the window's clock; not known until it is on screen.
    until: Option<f64>,
}

impl Notice {
    /// Whether there is a button on it.
    fn offers(&self) -> bool {
        self.offer.is_some() || self.missing.is_some()
    }

    /// Seconds it stays when nobody holds it.
    fn stays(&self) -> f64 {
        if self.uncalled {
            LONGER
        } else if self.offers() || self.tone == Tone::Wrong {
            LONG
        } else {
            SHORT
        }
    }
}

/// What is on screen now.
#[derive(Debug, Default)]
pub struct Notices {
    list: Vec<Notice>,
    last: u64,
    /// How often something did not work.
    complaints: u64,
    /// The one the pointer is on, which stays as long as it is.
    held: Option<u64>,
    /// Whether a page is over them, where nobody can read them.
    covered: bool,
    /// Whether something else is to be answered first, or another window is in front.
    asked: bool,
}

impl Notices {
    /// Says `words`.
    pub fn say(&mut self, words: impl Into<String>) {
        self.add(words.into(), Tone::Plain, None);
    }

    /// Says that something was done.
    pub fn done(&mut self, words: impl Into<String>) {
        self.add(words.into(), Tone::Done, None);
    }

    /// Says what did not work.
    pub fn complain(&mut self, words: impl Into<String>) {
        self.complaints += 1;
        self.add(words.into(), Tone::Wrong, None);
    }

    /// How often it was said that something did not work.
    pub fn complaints(&self) -> u64 {
        self.complaints
    }

    /// Says that something was done and offers `command` for it.
    pub fn done_with(&mut self, words: impl Into<String>, label: &str, command: Command) {
        self.add(words.into(), Tone::Done, Some((label.to_owned(), command)));
    }

    /// Says `words` and offers `command` on a button that says `label`.
    pub fn offer(&mut self, words: impl Into<String>, label: &str, command: Command) {
        self.add(words.into(), Tone::Plain, Some((label.to_owned(), command)));
    }

    /// The same for something that comes at a moment the person did not choose.
    pub fn offer_uncalled(&mut self, words: impl Into<String>, label: &str, command: Command) {
        let offer = Some((label.to_owned(), command));
        self.push(words.into(), Tone::Plain, offer, true);
    }

    fn add(&mut self, words: String, tone: Tone, offer: Option<(String, Command)>) {
        self.push(words, tone, offer, false);
    }

    fn push(
        &mut self,
        words: String,
        tone: Tone,
        offer: Option<(String, Command)>,
        uncalled: bool,
    ) {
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
            uncalled,
            until: None,
        });
        let most = if self.covered { WAITING } else { MOST };
        if self.list.len() > most {
            // What did not work stays before all else, and what nobody saw before what could be
            // read. Of what is alike the oldest goes.
            let weighs = |notice: &Notice| match (notice.tone, notice.until) {
                (Tone::Plain | Tone::Done, Some(_)) => 0,
                _ if notice.uncalled => 1,
                (Tone::Wrong, Some(_)) => 2,
                (Tone::Plain | Tone::Done, None) => 3,
                (Tone::Wrong, None) => 4,
            };
            let least = (0..self.list.len()).min_by_key(|at| self.list.get(*at).map(weighs));
            self.list.remove(least.unwrap_or(0));
        }
    }

    /// Takes away what says `words`, which is no longer news.
    pub fn take_back(&mut self, words: &str) {
        self.list.retain(|notice| notice.words != words);
    }

    /// Takes away what offers Undo or Redo. By now those would be about another change.
    pub fn end_undo(&mut self) {
        let is_it = |notice: &Notice| {
            let offer = notice.offer.as_ref();
            offer.is_some_and(|(_, of)| matches!(of, Command::Undo | Command::Redo))
        };
        self.list.retain(|notice| !is_it(notice));
    }

    /// Takes the one with this number away.
    pub fn close(&mut self, id: u64) {
        self.list.retain(|notice| notice.id != id);
    }

    /// The pointer came to the one with this number, or left it.
    fn hold(&mut self, id: u64, is_on: bool) {
        self.held = is_on.then_some(id);
    }

    /// What is on screen, the newest last. Older ones that nobody could read yet come after them.
    pub fn all(&self) -> &[Notice] {
        self.list.get(self.waiting()..).unwrap_or_default()
    }

    /// How many wait for room.
    fn waiting(&self) -> usize {
        self.list.len().saturating_sub(MOST)
    }

    /// Whether the time of `notice` does not run now.
    fn waits(&self, notice: &Notice) -> bool {
        self.covered || self.held == Some(notice.id) || self.asked && notice.uncalled
    }

    /// Takes away those whose time has come, and asks to be called again for the next. While a
    /// page `covers` them they wait, and have all their time after it. While something else
    /// `asks` for an answer, or the person is in another window, only those wait that came by
    /// themselves.
    pub fn poll(&mut self, covers: bool, asks: bool, tx: &mut Tx) -> bool {
        (self.covered, self.asked) = (covers, asks);
        let gone = self.age(tx.clock());
        if let Some(next) = self
            .list
            .iter()
            .filter_map(|notice| notice.until)
            .reduce(f64::min)
        {
            tx.wake_at_key(NOTICES, next);
        }
        if gone {
            // Nobody asked for it, and Rune would have them gone at once.
            tx.animated();
        }
        gone
    }

    fn age(&mut self, now: f64) -> bool {
        let before = self.list.len();
        let mut list = std::mem::take(&mut self.list);
        for notice in &mut list {
            if self.waits(notice) {
                notice.until = None;
            }
        }
        list.retain(|notice| notice.until.is_none_or(|until| until > now));
        self.list = list;
        let waiting = self.waiting();
        let mut list = std::mem::take(&mut self.list);
        for notice in list.iter_mut().skip(waiting) {
            if !self.waits(notice) {
                notice.until.get_or_insert(now + notice.stays());
            }
        }
        self.list = list;
        self.list.len() != before
    }
}

/// What is said at the foot of the files, in their middle. Few words fit beside a sidebar in a
/// small window: there it is in the middle of the window.
pub fn view(app: &App, files: Rect, (wide, high): (f32, f32)) -> El {
    let (left, right) = if files.w < ROOM {
        (0.0, 0.0)
    } else {
        (files.x, wide - files.x - files.w)
    };
    let below = high - files.y - files.h - style::GAP;
    rune::col()
        .key("notices")
        .pin(
            Some(left),
            None,
            Some(right),
            Some(below + crate::chrome::foot_high(&app.look) + 22.0),
        )
        .px(style::GAP)
        .items_center()
        .gap(8.0)
        .children(app.notices.all().iter().map(|notice| {
            let card = card(app, notice);
            // Several are one stack in the manner of Windows, as wide as each other.
            if app.look.is_windows() {
                card.w(WIDE)
            } else {
                card
            }
        }))
}

fn card(app: &App, notice: &Notice) -> El {
    let (look, id) = (&app.look, notice.id);
    let c = &look.colors;
    let button = |label: &str| Button::new(look, format!("offer/{id}"), label);
    let button = match (&notice.offer, notice.missing) {
        (Some((label, command)), _) => {
            let command = *command;
            let press = move |app: &mut App, tx: &mut Tx| {
                app.notices.close(id);
                app.run(command, tx);
            };
            let keys = keys::caps(&app.keymap, command);
            Some(button(label).caps(keys).on_press(press).el())
        }
        (None, Some(program)) => {
            let press = move |app: &mut App, _: &mut Tx| {
                app.notices.close(id);
                app.show_missing(program);
            };
            Some(button("How to Install").on_press(press).el())
        }
        (None, None) => None,
    };
    let row = look
        .comes_by_itself(rune::row().key(format!("notice/{id}")), Whence::Below)
        .min_h(40.0)
        .py(5.0)
        .pl(14.0)
        .pr(if button.is_some() { 5.0 } else { 14.0 })
        .gap(10.0)
        .items_center()
        .max_w(520.0)
        .role("status")
        .on_hover_change(move |app: &mut App, is_on, _: &mut Tx| app.notices.hold(id, is_on))
        .children(sign(look, notice.tone))
        .child(
            words(notice.words.clone(), style::TEXT, c.ink)
                .max_lines(4)
                .shrink(),
        );
    // One that offers something says how long there is to take it.
    let is_held = app.notices.waits(notice);
    let left = (button.is_some() && !look.still).then(|| time_left(look, notice, is_held));
    if !look.is_windows() {
        return look.floats(row.children(button).children(left), style::MENU);
    }
    let close = IconButton::new(look, format!("notice/{id}/close"), &icons::X, "Close")
        .on_press(move |app: &mut App, _: &mut Tx| app.notices.close(id))
        .el();
    let end = rune::el().grow(1.0);
    let row = row
        .min_h(look.seen(48.0))
        .pr(8.0)
        .gap(look.seen(12.0))
        .max_w_full()
        .child(end);
    let row = row.children(button).child(close).children(left);
    let row = look.float(row, style::MENU);
    match notice.tone {
        Tone::Plain | Tone::Done => row,
        Tone::Wrong => row.fill(wrong_ground(c)),
    }
}

/// The ground of what went wrong.
fn wrong_ground(c: &maia_theme::Colors) -> Color {
    maia_theme::between(c.raised, c.danger, 0.12)
}

/// What is before the words: nothing or a dot, or in the manner of Windows a sign.
fn sign(look: &Look, tone: Tone) -> Option<El> {
    let c = &look.colors;
    // A round one that is filled, in the middle of the first line.
    let filled = |color: Color, mark: El| {
        let side = look.seen(16.0);
        let round = rune::row()
            .size(side, side)
            .center()
            .radius(side / 2.0)
            .fill(color)
            .a11y_hidden();
        Some(round.child(mark.color(c.raised)))
    };
    match (look.is_windows(), tone) {
        (true, Tone::Plain) => filled(
            c.accent_text,
            rune::text("i").font(TextStyle::new(11.0, 800.0).lh(14.0)),
        ),
        (true, Tone::Done) => filled(c.good, rune::icon(&icons::CHECK, 11.0)),
        (true, Tone::Wrong) => filled(c.danger, rune::icon(&icons::X, 10.0)),
        (false, Tone::Plain | Tone::Done) => None,
        (false, Tone::Wrong) => Some(dot(c.danger, 8.0)),
    }
}

/// The line at the foot of `notice` that runs out with its time, and is whole while it is held.
fn time_left(look: &Look, notice: &Notice, is_held: bool) -> El {
    let line = rune::el()
        .key(if is_held { "whole" } else { "runs" })
        .w_full()
        .h_full()
        .fill(look.colors.accent);
    let runs = LoopSpec::slide(notice.stays(), [0.0, 0.0], [-1.0, 0.0])
        .easing(Easing::LINEAR)
        .follow_clock(true)
        .essential(true)
        .fps(20.0);
    rune::el()
        .pin(Some(12.0), None, Some(12.0), Some(0.0))
        .h(2.0)
        .clip_soft(0.0)
        .a11y_hidden()
        .child(if is_held {
            line
        } else {
            line.looping(runs).loop_times(1)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_in_the_round_sign_can_be_seen_and_the_words_read_on_its_ground() {
        for id in [maia_theme::OF_WINDOWS.0, maia_theme::OF_WINDOWS.1] {
            let c = maia_theme::by_id(id).colors();
            for round in [c.accent_text, c.danger] {
                let got = maia_theme::contrast(c.raised, round);
                assert!(got >= 3.0, "{id}: {got:.2}");
            }
            let got = maia_theme::contrast(c.ink, wrong_ground(&c));
            assert!(got >= 4.5, "{id}: {got:.2}");
        }
    }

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
    fn what_the_pointer_is_on_stays_and_has_all_its_time_afterwards() {
        let mut notices = Notices::default();
        notices.offer("Moved 3 items to the trash", "Undo", Command::Undo);
        notices.age(0.0);
        let id = notices.all()[0].id;
        notices.hold(id, true);
        assert!(!notices.age(LONG * 5.0));
        notices.hold(id, false);
        assert!(!notices.age(LONG * 5.0));
        assert!(!notices.age(LONG * 6.0 - 0.1));
        assert!(notices.age(LONG * 6.0));
    }

    #[test]
    fn what_is_said_under_a_page_waits_until_it_can_be_read() {
        let mut notices = Notices::default();
        notices.say("Done");
        notices.covered = true;
        assert!(!notices.age(0.0) && !notices.age(LONGER));
        notices.covered = false;
        assert!(!notices.age(LONGER) && !notices.age(LONGER + SHORT - 0.1));
        assert!(notices.age(LONGER + SHORT));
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

    /// The words of what is on screen, and of what still waits for its turn.
    fn told(notices: &Notices) -> [Vec<&str>; 2] {
        let shown = notices.all().iter().map(|it| it.words.as_str());
        let waits = &notices.list[..notices.list.len() - notices.all().len()];
        let waits = waits.iter().map(|it| it.words.as_str());
        [shown.collect(), waits.collect()]
    }

    #[test]
    fn what_nobody_could_read_yet_is_not_pushed_out() {
        let mut notices = Notices::default();
        notices.offer_uncalled("Updated", "What’s New", Command::WhatsNew);
        notices.covered = true;
        notices.say("one");
        notices.say("two");
        notices.complain("It did not work");
        notices.age(0.0);
        // The page is closed, and something is done before there was time to read.
        notices.covered = false;
        notices.age(10.0);
        let [shown, waits] = told(&notices);
        assert_eq!(
            (shown, waits),
            (vec!["one", "two", "It did not work"], vec!["Updated"])
        );
        notices.say("Copied");
        notices.age(11.0);
        let [shown, waits] = told(&notices);
        assert_eq!(
            (shown, waits),
            (vec!["two", "It did not work", "Copied"], vec!["Updated"])
        );
        // It comes when there is room, and has all its time from then on.
        let comes = 10.0 + SHORT;
        notices.age(comes);
        assert_eq!(told(&notices)[0], ["Updated", "It did not work", "Copied"]);
        notices.age(comes + LONGER - 0.1);
        assert_eq!(told(&notices)[0], ["Updated"]);
        assert!(notices.age(comes + LONGER));
    }

    #[test]
    fn a_complaint_stays_before_what_came_by_itself() {
        let mut notices = Notices::default();
        notices.complain("It did not work");
        for it in 0..9 {
            notices.offer_uncalled(it.to_string(), "Show", Command::WhatsNew);
        }
        assert_eq!(told(&notices)[0], ["It did not work", "7", "8"]);
    }

    #[test]
    fn a_complaint_that_was_seen_goes_after_what_weighs_less() {
        let mut notices = Notices::default();
        notices.complain("It did not work");
        notices.say("one");
        notices.say("two");
        notices.age(0.0);
        notices.say("three");
        assert_eq!(told(&notices)[0], ["It did not work", "two", "three"]);

        // Where only complaints were seen, what came by itself makes way.
        let mut notices = Notices {
            asked: true,
            ..Notices::default()
        };
        notices.complain("It did not work");
        notices.complain("Nor did this");
        notices.offer_uncalled("Updated", "What’s New", Command::WhatsNew);
        notices.age(0.0);
        notices.complain("Nor this");
        assert_eq!(
            told(&notices)[0],
            ["It did not work", "Nor did this", "Nor this"]
        );
    }

    #[test]
    fn what_came_by_itself_waits_until_a_question_is_answered() {
        let mut notices = Notices::default();
        notices.offer_uncalled("Updated", "What’s New", Command::WhatsNew);
        notices.say("Copied");
        notices.asked = true;
        notices.age(0.0);
        notices.age(LONGER * 2.0);
        assert_eq!(told(&notices)[0], ["Updated"]);
        notices.asked = false;
        assert!(!notices.age(LONGER * 2.0));
        assert!(notices.age(LONGER * 3.0));
    }
}
