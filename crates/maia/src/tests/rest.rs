//! Waiting until the window is at rest. None of it goes on for ever, and what takes long says what it
//! waits for.

use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};
use std::io::Write;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use maia_base::work;
use maia_ops::Phase;

use super::{FRAME, Stage};
use crate::dialog::Dialog;
use crate::jobs::{Asked, Running};

/// What has not come to rest by then never does.
const LONGEST: Duration = Duration::from_secs(30);
/// What works out of sight has longer: only what never comes takes this long, however busy the
/// computer is.
const LONGEST_UNSEEN: Duration = Duration::from_mins(1);
/// The same while nothing on screen moves.
const LONGEST_STILL: Duration = Duration::from_secs(20);
/// What takes this long is told of, even if it does come to rest.
const LONG: Duration = Duration::from_secs(5);

/// What kept a window from rest, and in how many looks.
#[derive(Default)]
struct Waits {
    looks: BTreeMap<&'static str, usize>,
    drawing: Duration,
}

impl Display for Waits {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} went into drawing", self.drawing)?;
        for (what, looks) in &self.looks {
            write!(f, ", {looks} looks waited for {what}")?;
        }
        Ok(())
    }
}

/// Tells of `what` when it does not come back while the answer lives.
fn guard(what: &'static str) -> Sender<()> {
    let (alive, is_over) = channel();
    let test = name();
    work::start("guard", move || {
        if is_over.recv_timeout(LONGEST * 2) == Err(RecvTimeoutError::Timeout) {
            tell(&format!("{test} does not come back from {what}"));
        }
    });
    alive
}

/// The test that this thread runs.
fn name() -> String {
    thread::current().name().unwrap_or_default().to_owned()
}

/// Says it at once, also of tests that go well or never end.
fn tell(what: &str) {
    let _ = writeln!(std::io::stderr(), "{what}");
}

impl Stage {
    /// Waits until lists are read and changes to files are over, and draws until nothing moves.
    pub fn rest(&mut self) {
        let _alive = guard("resting");
        let begun = Instant::now();
        let mut waits = Waits::default();
        let mut rested = 0;
        while begun.elapsed() < LONGEST {
            let mut unsettled = None;
            self.window.update(|app, _| unsettled = app.settle());
            let draws = Instant::now();
            let moves = self.window.frame(FRAME);
            waits.drawing += draws.elapsed();
            let mut found = false;
            for what in unsettled.into_iter().chain(self.is_busy_with(moves)) {
                *waits.looks.entry(what).or_default() += 1;
                found = true;
            }
            // Twice in a row: what was changed on the disk can be on its way here.
            rested = if found { 0 } else { rested + 1 };
            if rested == 2 {
                if begun.elapsed() > LONG {
                    let test = thread::current().name().unwrap_or_default().to_owned();
                    tell(&format!(
                        "{test} rested after {:?}: {waits}",
                        begun.elapsed()
                    ));
                }
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let app = &self.window.state;
        let job = |it: &Running| format!("{:?}, asked {:?}", it.job.progress(), it.asked);
        let jobs: Vec<_> = app.jobs.running.iter().map(job).collect();
        let next = &app.underway.name_next;
        let sums = &app.engines.totals;
        panic!(
            "it never comes to rest: {waits}\njobs: {jobs:#?}\nwaits to name {next:?}\n{sums:?}"
        );
    }

    /// What still goes on as far as the window can say.
    fn is_busy_with(&self, moves: bool) -> impl Iterator<Item = &'static str> {
        let app = &self.window.state;
        let open = app.over.dialog.as_deref();
        // Behind a paused job, or one with an open question, others wait.
        let stands = |it: &Running| {
            // What was just answered goes on, though the job may not have woken yet.
            let is_asking = matches!(it.job.progress().phase, Phase::Asking(clash)
                if it.asked != Asked::Answered(clash.from.clone()));
            is_asking || it.job.is_paused() || matches!(it.asked, Asked::Left(_) | Asked::Waits(_))
        };
        let running = &app.jobs.running;
        let works = !running.is_empty() && !running.iter().any(stands);
        let parts = [
            ("something that moves", moves),
            ("a job", works),
            ("something that is written", !app.engines.writes.is_empty()),
            ("views", app.views.is_busy()),
            ("a dialog", open.is_some_and(Dialog::is_busy)),
            ("a change by git", app.git.is_changing()),
            ("a preview", app.inspect_reads()),
            ("keys for an editor", app.is_holding_keys()),
            ("the places", app.sidebar.is_looking()),
            ("a server", app.waits_for_a_server()),
            ("an answer", !app.later.is_empty()),
            ("a program that is started", !app.launching.is_empty()),
            ("a name that is asked for", app.underway.name_next.is_some()),
        ];
        parts
            .into_iter()
            .filter_map(|(what, is_so)| is_so.then_some(what))
    }

    /// Draws until it is so, for what works out of sight.
    pub fn comes_to(&mut self, what: &str, is: impl Fn(&mut Self) -> bool) {
        self.soon(what, is);
        self.rest();
    }

    /// The same without the rest, while something else is still at work.
    pub(super) fn soon(&mut self, what: &str, is: impl Fn(&mut Self) -> bool) {
        let begun = Instant::now();
        let mut still_since = begun;
        while begun.elapsed() < LONGEST_UNSEEN && still_since.elapsed() < LONGEST_STILL {
            if self.window.frame(FRAME) {
                still_since = Instant::now();
            }
            if is(self) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        let elements = self.window.elements();
        let words: Vec<_> = elements.into_iter().filter_map(|el| el.text).collect();
        panic!("it never comes to this: {what}\non screen: {words:?}");
    }
}
