//! Closing the window: what would be lost by it is asked about first, and jobs come to an end.

use std::time::{Duration, Instant};

use maia_base::say;
use maia_desktop::update::Updater;
use maia_ui::icons;
use rune::{QuitResponse, Tx, WakeKey};

use crate::app::App;
use crate::ask::Ask;
use crate::files::{JOB_SEEN_AFTER, jobs_seen};

/// A job that is told to stop takes away what is half done. One that takes longer than this is
/// stuck on a drive that does not answer.
const STOPS: Duration = Duration::from_secs(10);
/// How often it is looked whether they have stopped.
pub(crate) const LOOK: Duration = Duration::from_millis(2);
/// Wakes a window that only waits, to ask once that lasts.
const LASTS: WakeKey = WakeKey::new(7);

/// What becomes of the window when something is under way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quits {
    /// It stays.
    #[default]
    No,
    /// It goes as soon as all is done, and asks when a job takes long enough to be noticed.
    Soon,
    /// It goes once all is done: the person said so.
    WhenDone,
    /// It goes now, and jobs stop.
    Now,
}

/// How the window closes.
#[derive(Debug, Default)]
pub struct Quitting {
    pub quits: Quits,
    /// The person said that it may close, whatever is not saved.
    pub gives_up: bool,
    /// Starts the version that is ready once this one has closed. The person can still stay.
    pub(crate) starts_next: Option<Updater>,
    /// Whether closing was tried since that was asked for.
    tried: bool,
    /// Maia closes because the person wants it to. The end of a session asks nobody.
    agreed: bool,
    /// How often something had not worked when it began to wait.
    complaints: u64,
}

impl App {
    /// Whether the window may close, or something has to be asked or finished before that.
    pub fn may_quit(&mut self) -> QuitResponse {
        self.quitting.tried = true;
        // It counts for this once: who goes back to the window has not given up a change.
        let gives_up = std::mem::take(&mut self.quitting.gives_up);
        let before = self.quitting.quits;
        if !gives_up && !self.edits_let_quit() {
            self.stay();
            return QuitResponse::Defer;
        }
        if self.is_all_done() || before == Quits::Now {
            self.give_up_edits();
            self.quitting.agreed = true;
            return QuitResponse::Quit;
        }
        self.wait_to_quit(Quits::Soon);
        self.quitting.gives_up = gives_up;
        // Asked for twice, it takes too long for the person.
        if !self.ask_to_stop_jobs() && before != Quits::No {
            self.ask_to_quit_at_once();
        }
        self.engines.bell.wake().wake();
        QuitResponse::Defer
    }

    fn is_all_done(&self) -> bool {
        self.jobs.running.is_empty() && self.engines.writes.is_empty()
    }

    /// The window closes once all is done.
    pub(crate) fn wait_to_quit(&mut self, quits: Quits) {
        self.quitting.quits = quits;
        self.quitting.complaints = self.notices.complaints();
    }

    /// Does not close for now if it was only waiting for a job, which asks the person instead.
    pub(crate) fn stay_to_ask(&mut self) {
        if self.quitting.quits != Quits::Now {
            self.stay();
        }
    }

    /// It does not close after all.
    pub(crate) fn stay(&mut self) {
        self.quitting.quits = Quits::No;
        self.quitting.gives_up = false;
    }

    /// Closes the window when that was only waiting for what was under way. True when it asks
    /// something.
    pub(crate) fn poll_quit(&mut self, tx: &mut Tx) -> bool {
        if matches!(self.quitting.quits, Quits::No | Quits::Now) {
            // Whoever stays after all closes Maia another time for another reason.
            let stays = self.quitting.quits == Quits::No && !self.quitting.gives_up;
            if stays && self.quitting.tried && self.over.dialog.is_none() {
                self.quitting.starts_next = None;
                self.quitting.tried = false;
            }
            return false;
        }
        if !self.is_all_done() {
            tx.wake_after_key(LASTS, JOB_SEEN_AFTER);
            return self.quitting.quits == Quits::Soon && self.ask_to_stop_jobs();
        }
        // What went wrong is to be seen.
        let has_failed = self.notices.complaints() != self.quitting.complaints;
        if has_failed || self.files.transfers.unseen != 0 || self.has_waiting() {
            self.stay();
        } else {
            self.quitting.quits = Quits::No;
            // Rune asks for it a moment later. Until then nobody has decided to stay.
            self.quitting.tried = false;
            tx.request_quit();
        }
        false
    }

    /// Asks what becomes of the jobs and of what git does, once one of them lasts. False when none does.
    fn ask_to_stop_jobs(&mut self) -> bool {
        let (git, lasts) = self.engines.writes.long();
        if jobs_seen(self).next().is_none() && lasts < JOB_SEEN_AFTER {
            return false;
        }
        let jobs = self.jobs.running.iter().map(|it| it.job.label.doing());
        let title = match jobs.chain(git).collect::<Vec<_>>().as_slice() {
            [one] => format!("{one} is not done yet"),
            many => format!("{} are not done yet", say::count(many.len(), "job", "jobs")),
        };
        let about = "Stopping takes away again what is half done. What is whole stays.";
        self.ask_whether_to_wait(title, about, "Stop and Quit");
        true
    }

    /// Asks whether what is written is waited for.
    fn ask_to_quit_at_once(&mut self) {
        let Some(doing) = self.engines.writes.first() else {
            return;
        };
        let about = "The disk has not answered yet. What is being written may be lost if you quit \
                     now.";
        self.ask_whether_to_wait(format!("{doing} is not done yet"), about, "Quit Anyway");
    }

    fn ask_whether_to_wait(&mut self, title: String, about: &'static str, now: &'static str) {
        let gives_up = self.quitting.gives_up;
        self.stay();
        self.show_over(
            Ask::new(&icons::ARROW_UP_DOWN, title, about)
                .answer(now, move |app, tx| {
                    app.quitting.gives_up = gives_up;
                    app.quitting.quits = Quits::Now;
                    tx.request_quit();
                })
                .answer("Quit When Done", move |app, _| {
                    app.quitting.gives_up = gives_up;
                    app.wait_to_quit(Quits::WhenDone);
                    app.jobs.running.iter().for_each(|it| it.job.resume());
                }),
        );
    }

    /// Stops the jobs and git and waits until what is half done is gone and files are saved, then writes
    /// down what can be taken back.
    pub(crate) fn finish_jobs(&mut self) {
        // Those in line first, or they would begin when the one before them stops.
        let last_first = self.jobs.running.iter().rev();
        last_first.for_each(|it| it.job.cancel());
        self.git.changes.wind_up();
        let end = Instant::now() + STOPS;
        while self.jobs.running.iter().any(|it| !it.job.is_finished()) && Instant::now() < end {
            std::thread::sleep(LOOK);
        }
        // What is taken in can have something more written: a text that was typed on meanwhile.
        while self.engines.writes.wait(end) && self.take_written() {}
        self.poll_jobs(true);
        self.jobs.finish();
    }

    /// Asks for the version that is ready to start once this one has closed.
    pub(crate) fn start_after(&mut self, updater: Updater) {
        self.quitting.starts_next = Some(updater);
        self.quitting.tried = false;
    }

    /// Whether another version starts when this one is gone. As a session ends nothing new begins,
    /// for it would be cut off.
    fn starts_next(&self) -> bool {
        self.quitting.agreed && self.quitting.starts_next.is_some()
    }

    /// Has the version that is ready start when this one is gone, if that was asked for.
    pub(crate) fn start_next(&mut self) {
        let is_wanted = self.starts_next();
        if let Some(updater) = self.quitting.starts_next.take().filter(|_| is_wanted) {
            // Nobody is there to be told. The next Maia says it where it can.
            let _ = updater.start_again();
        }
    }

    /// Takes in what was written and can be taken back. True when that has more written.
    fn take_written(&mut self) -> bool {
        self.poll_tagging();
        self.take_saves()
    }
}

#[cfg(test)]
mod tests {
    use maia_ops::{Task, Transfer};

    use super::*;
    use crate::files::scenes;
    use crate::tests::{Stage, slow_disk};

    #[test]
    fn the_window_waits_for_jobs_when_it_is_told_to() {
        let mut stage = Stage::new(&["Documents/a.txt"]);
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        stage.window.update(|app, _| scenes::chip(app));
        stage.rest();
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        stage.rest();
        assert!(stage.shows("3 jobs are not done yet"));
        stage.click("ask/no");
        assert_eq!(stage.app().quitting.quits, Quits::No);
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        stage.rest();
        // The one that is paused goes on, or it would never be done.
        stage.click("ask/1");
        stage.comes_to("all are done", |stage| stage.app().jobs.running.is_empty());
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        let backup = stage.folder.path().join("state/scenes/jobs/Backup");
        assert_eq!(std::fs::read_dir(backup).unwrap().count(), 3);
    }

    /// Every way out is one on which something may still be asked.
    #[test]
    fn the_command_does_not_go_past_the_questions() {
        let mut stage = Stage::new(&["a.txt"]);
        let mut tx = Tx::at(0.0);
        stage.app().run(maia_config::Command::Quit, &mut tx);
        assert_eq!(tx.requested().shell(), None);
    }

    #[test]
    fn who_stays_has_no_other_version_started_later() {
        let mut stage = Stage::new(&["Documents/a.txt"]);
        stage.window.update(|app, _| scenes::chip(app));
        stage.rest();
        let asks = |stage: &mut Stage| {
            let updater = stage.app().updater().unwrap();
            stage.app().start_after(updater);
            stage.rest();
            assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
            stage.rest();
        };
        asks(&mut stage);
        assert!(stage.app().quitting.starts_next.is_some(), "it is asked");
        stage.click("ask/no");
        stage.rest();
        assert!(stage.app().quitting.starts_next.is_none());
        asks(&mut stage);
        stage.click("ask/0");
        stage.rest();
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        assert!(stage.app().quitting.starts_next.is_some());
    }

    #[test]
    fn a_short_job_that_is_waited_for_does_not_lose_the_update() {
        let mut stage = Stage::new(&["a.txt", "into/"]);
        let copy = Transfer::new(vec![stage.path("a.txt")], stage.path("into"));
        let updater = stage.app().updater().unwrap();
        stage.app().start_after(updater);
        stage.app().start(Task::Copy(copy), None);
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        stage.comes_to("it is there", |stage| stage.is("into/a.txt"));
        // Maia looks around once more before the window asks whether it may close.
        stage.rest();
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        assert!(stage.app().starts_next());
    }

    /// The session can end while the person is asked. It closes the window without `may_quit`.
    #[test]
    fn as_the_session_ends_no_other_version_is_started() {
        let mut stage = Stage::new(&["Documents/a.txt"]);
        stage.window.update(|app, _| scenes::chip(app));
        stage.rest();
        let updater = stage.app().updater().unwrap();
        stage.app().start_after(updater);
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        assert!(!stage.app().starts_next());
        stage.rest();
        stage.click("ask/0");
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        assert!(stage.app().starts_next());
    }

    #[test]
    fn jobs_that_are_stopped_leave_nothing_half_done() {
        let mut stage = Stage::new(&["Documents/a.txt"]);
        stage.window.update(|app, _| scenes::chip(app));
        stage.rest();
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        stage.rest();
        stage.click("ask/0");
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        stage.app().finish_jobs();
        assert!(stage.app().jobs.running.is_empty());
        let backup = stage.folder.path().join("state/scenes/jobs/Backup");
        assert_eq!(std::fs::read_dir(backup).unwrap().count(), 0);
    }

    /// A copy that takes a moment is not asked about: the window goes when it is there.
    #[test]
    fn a_short_job_is_only_waited_for() {
        let mut stage = Stage::new(&["a.txt", "into/"]);
        let transfer = Transfer::new(vec![stage.path("a.txt")], stage.path("into"));
        stage.app().start(Task::Copy(transfer), None);
        let quits = stage.app().may_quit();
        assert_eq!(quits, QuitResponse::Defer);
        assert!(stage.app().over.dialog.is_none());
        stage.comes_to("it is there", |stage| stage.is("into/a.txt"));
        stage.rest();
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        assert!(stage.app().over.dialog.is_none());
    }

    /// What was written is there and can be taken back, also when the window waits no longer.
    #[test]
    fn tags_are_written_before_the_window_goes() {
        let mut stage = Stage::new(&["a.txt"]);
        let kept = maia_fs::tags::write(&stage.path("a.txt"), &["old".to_owned()]);
        if !maia_testkit::has(maia_testkit::TAGS, kept.is_ok()) {
            return;
        }
        let tags = |stage: &Stage| maia_fs::tags::read(&stage.path("a.txt"));
        let disk = slow_disk(&mut stage);
        let paths = vec![stage.path("a.txt")];
        stage.app().tag(paths.clone(), "new");
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        assert!(stage.app().over.dialog.is_none(), "it is only waited for");
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        assert!(stage.app().over.dialog.is_some());
        drop(disk);
        stage.rest();
        assert!(stage.shows("Tagging a.txt is not done yet"));
        stage.click("ask/no");
        assert_eq!(tags(&stage), ["old", "new"]);
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);

        let disk = slow_disk(&mut stage);
        stage.app().untag(paths, "old");
        stage.app().quitting.quits = Quits::Now;
        assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        maia_base::work::start("a slow disk", move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(disk);
        });
        let before = stage
            .app()
            .jobs
            .stack
            .next_undo()
            .map(|it| it.label.clone());
        stage.app().finish_jobs();
        assert_eq!(tags(&stage), ["new"]);
        assert_ne!(
            stage
                .app()
                .jobs
                .stack
                .next_undo()
                .map(|it| it.label.clone()),
            before
        );
    }

    /// A job that did nothing yet, as it has to ask, is not done.
    #[test]
    fn the_window_stays_when_what_it_waited_for_asks() {
        for is_covered in [false, true] {
            let mut stage = Stage::without_trash(&["a.txt", "b.txt"]);
            std::fs::write(stage.path("b.txt"), "earlier").unwrap();
            let task = Task::PutBack {
                version: stage.path("b.txt"),
                to: stage.path("a.txt"),
            };
            // What is written lasts, so the window never rests until it is done.
            let disk = slow_disk(&mut stage);
            let app = stage.app();
            app.write_then("Trying".to_owned(), || (), |_, (), _| {});
            assert_eq!(app.may_quit(), QuitResponse::Defer);
            if is_covered {
                // Asked for twice, it asks as well.
                assert_eq!(app.may_quit(), QuitResponse::Defer);
                assert!(app.over.dialog.is_some());
            }
            app.start(task, None);
            let end = Instant::now() + Duration::from_secs(20);
            while !stage.app().jobs.running.is_empty() {
                assert!(Instant::now() < end, "the job does not end");
                std::thread::sleep(Duration::from_millis(5));
                stage.window.frame(0.0);
            }
            if is_covered {
                let app = stage.app();
                app.close_dialog();
                app.wait_to_quit(Quits::WhenDone);
            }
            drop(disk);
            stage.sees("Restore a.txt?");
            assert!(stage.app().quitting.tried, "it was closed all the same");
            assert_eq!(stage.app().quitting.quits, Quits::No);
        }
    }

    /// Nobody has answered it by saying that the rest is waited for.
    #[test]
    fn the_window_stays_when_a_job_asks_under_the_question_about_closing() {
        for is_covered in [false, true] {
            let mut stage = Stage::without_trash(&["a.txt", "b.txt"]);
            let (version, to) = (stage.path("b.txt"), stage.path("a.txt"));
            stage
                .window
                .update(|app, _| app.start(Task::PutBack { version, to }, None));
            stage.sees("Restore a.txt?");
            stage.pause();
            let disk = slow_disk(&mut stage);
            let app = stage.app();
            app.write_then("Trying".to_owned(), || (), |_, (), _| {});
            assert_eq!(app.may_quit(), QuitResponse::Defer);
            assert_eq!(app.may_quit(), QuitResponse::Defer);
            app.close_dialog();
            app.wait_to_quit(Quits::WhenDone);
            if is_covered {
                app.show_over(Ask::new(&icons::ARROW_UP_DOWN, "Something else?", ""));
            }
            drop(disk);
            stage.rest();
            assert!(stage.app().quitting.tried, "it was closed all the same");
            assert_eq!(stage.app().quitting.quits, Quits::No);
            if is_covered {
                stage.app().close_dialog();
                stage.rest();
            }
            assert!(stage.shows("Restore a.txt?"));
            assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
        }
    }

    #[test]
    fn the_window_stays_when_what_it_waited_for_failed() {
        let mut stage = Stage::new(&["a.txt"]);
        let disk = slow_disk(&mut stage);
        stage.app().write_then(
            "Trying".to_owned(),
            || (),
            |app, (), _| {
                app.notices.complain("It did not work");
            },
        );
        assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
        assert_eq!(stage.app().quitting.quits, Quits::Soon);
        drop(disk);
        stage.rest();
        assert_eq!(stage.app().quitting.quits, Quits::No);
        assert!(stage.shows("It did not work"));
    }
}
