//! Looking once a day whether there is a newer Maia, since a mistake that is mended helps nobody
//! who does not hear of it.
//!
//! GitHub is asked what the latest release is, and nothing else is sent. Nothing is downloaded or
//! installed before the person says so. No answer is no news: whoever is without a network is left
//! in peace. The first look is a day after Maia learned to look, so that who does not want it can
//! turn it off before anything leaves the computer.

use std::sync::mpsc::Receiver;
use std::time::{SystemTime, UNIX_EPOCH};

use maia_config::Command;
use maia_desktop::update::State;
use rune::{Tx, WakeKey};

use crate::app::App;
use crate::options::Part;

const LOOKS: WakeKey = WakeKey::new(8);
/// Seconds between two answers.
const DAY: u64 = 24 * 60 * 60;
/// Seconds after the window opened: a start has better things to do.
const FIRST: f64 = 10.0;
/// Seconds until it is seen again whether a day has gone by, and until a question without an
/// answer is asked again.
const AGAIN: f64 = 60.0 * 60.0;

/// How far this window is with it.
#[derive(Debug, Default)]
pub(super) struct Daily {
    /// Whether this window looks at all. One that is there to ask for a file does not.
    on: bool,
    /// When it thinks of it next, on its own clock.
    due: Option<f64>,
    /// Says whether GitHub answered, once it was asked.
    asked: Option<Receiver<bool>>,
}

/// Whether a day has gone by since `last`. A clock that was put back would otherwise keep it
/// waiting for as long as it had been ahead.
fn is_due(last: u64, now: u64) -> bool {
    now.checked_sub(last).is_none_or(|since| since >= DAY)
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

impl App {
    /// Has this window look from now on. The first time, a person who knew Maia without this is told
    /// of it.
    pub(crate) fn look_every_day(&mut self, is_first_start: bool) {
        self.setup.daily.on = true;
        if self.saved.update_looked > 0 {
            return;
        }
        self.saved.update_looked = now();
        self.keep_saved();
        if self.settings.check_updates && !is_first_start {
            self.options_part = Part::System;
            self.notices.offer_uncalled(
                "Maia now asks GitHub once a day whether a newer version is out. Options can turn that off",
                "Options",
                Command::Options,
            );
        }
    }

    /// Looks when it is time to, and tells of a newer version. Whether there is something to draw,
    /// also how far an update is that the person asked for.
    pub(crate) fn poll_daily(&mut self, tx: &mut Tx) -> bool {
        let is_further = self.setup.has_come_further();
        is_further | self.look_when_due(tx)
    }

    fn look_when_due(&mut self, tx: &mut Tx) -> bool {
        if !self.setup.daily.on {
            return false;
        }
        let said = self.take_answer();
        let clock = tx.clock();
        let due = *self.setup.daily.due.get_or_insert(clock + FIRST);
        if clock >= due {
            self.setup.daily.due = Some(clock + AGAIN);
            if self.settings.check_updates && is_due(self.saved.update_looked, now()) {
                let updater = self.updater();
                self.setup.daily.asked = updater.and_then(|updater| updater.look());
            }
        }
        if let Some(due) = self.setup.daily.due {
            tx.wake_at_key(LOOKS, due);
        }
        said
    }

    fn take_answer(&mut self) -> bool {
        let Some(asked) = &self.setup.daily.asked else {
            return false;
        };
        let state = self.setup.update();
        // Whether there was an answer is told before the state changes.
        if state == State::Checking {
            return false;
        }
        let answered = asked.try_recv() == Ok(true);
        self.setup.daily.asked = None;
        if !answered {
            return false;
        }
        self.saved.update_looked = now();
        self.keep_saved();
        // It may have been turned off meanwhile.
        let State::Available(release) = state else {
            return false;
        };
        if !self.settings.check_updates {
            return false;
        }
        let does = if self.setup.replaces_itself() {
            "Update"
        } else {
            "Get It"
        };
        let words = format!("Maia {} is out", release.number());
        self.notices
            .offer_uncalled(words, does, Command::UpdateMaia);
        true
    }

    /// Gets the newer version that is known, or looks for one, and shows how far that is.
    pub(super) fn update_maia(&mut self, tx: &mut Tx) {
        // What is ready is started by the button that says so: that closes the window.
        if !matches!(self.setup.update(), State::Ready(_)) {
            self.next_update(tx);
        }
        self.show_options(Part::System, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_goes_by_between_two_looks_whatever_the_clock_does() {
        assert!(!is_due(1_000, 1_000) && !is_due(1_000, 1_000 + DAY - 1));
        assert!(is_due(1_000, 1_000 + DAY));
        assert!(is_due(1_000 + 40 * DAY, 1_000), "the clock was put back");
    }
}
