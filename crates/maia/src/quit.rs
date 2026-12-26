//! Closing the window: what would be lost by it is asked about first, and jobs come to an end.

use std::time::{Duration, Instant};

use maia_base::say;
use maia_ui::icons;
use rune::{QuitResponse, Tx};

use crate::app::App;
use crate::ask::Ask;
use crate::files::jobs_seen;

/// A job that is told to stop takes away what is half done. One that takes longer than this is
/// stuck on a drive that does not answer.
const STOPS: Duration = Duration::from_secs(10);
/// How often it is looked whether they have stopped.
pub(crate) const LOOK: Duration = Duration::from_millis(2);

/// What becomes of the window when jobs are under way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quits {
    /// It stays.
    #[default]
    No,
    /// It goes as soon as they are done, and asks when that takes long enough to be noticed.
    Soon,
    /// It goes once they are done: the person said so.
    WhenDone,
    /// It goes now, and they stop.
    Now,
}

impl App {
    /// Whether the window may close, or something has to be asked or finished before that.
    pub fn may_quit(&mut self) -> QuitResponse {
        // It counts for this once: who goes back to the window has not given up a change.
        let gives_up = std::mem::take(&mut self.inspect.may_quit);
        if !gives_up && !self.edits_let_quit() {
            self.jobs.quits = Quits::No;
            return QuitResponse::Defer;
        }
        if self.jobs.running.is_empty() || self.jobs.quits == Quits::Now {
            return QuitResponse::Quit;
        }
        self.jobs.quits = Quits::Soon;
        self.inspect.may_quit = gives_up;
        self.ask_to_quit();
        QuitResponse::Defer
    }

    /// Closes the window when that was only waiting for the jobs.
    pub(crate) fn poll_quit(&mut self, tx: &mut Tx) {
        match self.jobs.quits {
            Quits::Soon | Quits::WhenDone if self.jobs.running.is_empty() => {
                // What went wrong is to be seen.
                self.jobs.quits = Quits::No;
                if self.files.transfers.unseen == 0 {
                    tx.request_quit();
                } else {
                    self.inspect.may_quit = false;
                }
            }
            Quits::Soon => self.ask_to_quit(),
            Quits::No | Quits::WhenDone | Quits::Now => {}
        }
    }

    /// Asks what becomes of the jobs, once one of them lasts.
    fn ask_to_quit(&mut self) {
        if jobs_seen(self).next().is_none() {
            return;
        }
        self.jobs.quits = Quits::No;
        let gives_up = std::mem::take(&mut self.inspect.may_quit);
        let title = match self.jobs.running.as_slice() {
            [one] => format!("{} is not done yet", one.job.label.doing()),
            many => format!("{} are not done yet", say::count(many.len(), "job", "jobs")),
        };
        let about = "Stopping takes away again what is half done. What is whole stays.";
        self.show_over(
            Ask::new(&icons::ARROW_UP_DOWN, title, about)
                .answer("Stop and Quit", move |app, tx| {
                    app.inspect.may_quit = gives_up;
                    app.jobs.quits = Quits::Now;
                    tx.request_quit();
                })
                .answer("Quit When Done", move |app, _| {
                    app.inspect.may_quit = gives_up;
                    app.jobs.quits = Quits::WhenDone;
                    app.jobs.running.iter().for_each(|it| it.job.resume());
                }),
        );
    }

    /// Stops the jobs and waits until what is half done is gone and files are saved, then writes
    /// down what can be taken back.
    pub(crate) fn finish_jobs(&mut self) {
        // Those in line first, or they would begin when the one before them stops.
        let last_first = self.jobs.running.iter().rev();
        last_first.for_each(|it| it.job.cancel());
        let end = Instant::now() + STOPS;
        while self.jobs.running.iter().any(|it| !it.job.is_finished()) && Instant::now() < end {
            std::thread::sleep(LOOK);
        }
        self.finish_saves(end);
        self.poll_jobs(true);
        self.jobs.finish();
    }
}

#[cfg(test)]
mod tests {
    use maia_ops::{Task, Transfer};

    use super::*;
    use crate::files::scenes;
    use crate::tests::Stage;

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
        assert_eq!(stage.app().jobs.quits, Quits::No);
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
}
