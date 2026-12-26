//! Who changed each line of a file last, beside its numbers.

use std::io;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::{say, time};
use maia_git::blame::{Blame, blame};
use maia_git::people::{ago, short_ago};
use maia_ui::{Item, icons};
use rune::{Color, El, Tx};

use super::Text;
use crate::app::App;
use crate::inspect::paper::Letters;
use crate::panels::Id;
use crate::popup::Lines;

/// From this width on there is room for names.
const WIDE: f32 = 380.0;
/// Without names there is a stripe in the colour of the age.
const STRIPE: f32 = 8.0;
/// The width of names and ages, in letters.
const LETTERS: f32 = 15.0;
/// Days after which a change is as old as it gets.
const OLD: f32 = 5.0 * 365.0;

/// The commits of the lines, once they are read.
pub(super) enum Who {
    Reading(Receiver<io::Result<Blame>>),
    Found(Blame),
    Failed,
}

impl Who {
    pub fn found(&self) -> Option<&Blame> {
        match self {
            Self::Found(blame) => Some(blame),
            Self::Reading(_) | Self::Failed => None,
        }
    }

    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Reading(_))
    }
}

impl Text {
    /// The width of what is said of each line's commit in a preview this wide.
    pub(super) fn blame_width(&self, app: &App, letter: f32, wide: f32) -> f32 {
        let is_on = app.inspect.options.blame && self.repository.is_some();
        if !is_on || self.lines().is_none() || !self.filter.is_empty() {
            0.0
        } else if wide < WIDE {
            STRIPE
        } else {
            (LETTERS * letter).round() + STRIPE + 4.0
        }
    }

    /// Has the commits read when they are wanted. True when they have come.
    pub(super) fn poll_blame(&mut self, app: &mut App) -> bool {
        if !app.inspect.options.blame {
            return self.who.take().is_some();
        }
        match &self.who {
            None => {
                let Some(repository) = self.repository.clone() else {
                    return false;
                };
                let path = self.path.clone();
                let read = app.engines.long_errand(move || blame(&repository, &path));
                self.who = Some(Who::Reading(read));
                false
            }
            Some(Who::Reading(reading)) => match reading.try_recv() {
                Ok(Ok(blame)) => {
                    self.who = Some(Who::Found(blame));
                    true
                }
                Ok(Err(error)) => {
                    app.notices.say(say::error(&error));
                    self.who = Some(Who::Failed);
                    true
                }
                Err(TryRecvError::Empty) => false,
                Err(TryRecvError::Disconnected) => {
                    self.who = Some(Who::Failed);
                    true
                }
            },
            Some(Who::Found(_) | Who::Failed) => false,
        }
    }
}

/// The colour of a change: the accent when it is new, and paler the older it is.
fn color_of(time: i64, now: i64, new: Color, old: Color) -> Color {
    let days = (now - time).max(0) as f32 / 86_400.0;
    let share = ((1.0 + days).ln() / (1.0 + OLD).ln()).clamp(0.0, 1.0);
    new.mix(old, share)
}

/// What stands before `line`: a stripe for the age of its commit, and who made it where another
/// one begins.
pub(super) fn gutter(
    app: &App,
    id: Id,
    blame: &Blame,
    line: usize,
    is_first: bool,
    wide: f32,
    letters: &Letters,
) -> El {
    let look = &app.look;
    let c = &look.colors;
    let whole = rune::row()
        .key("who")
        .size(wide, letters.high)
        .items_center()
        .gap(6.0);
    let Some(commit) = blame.line(line) else {
        return whole;
    };
    let now = time::now();
    let is_new = !commit.is_committed();
    let color = if is_new {
        c.faint
    } else {
        color_of(commit.time, now, c.accent, c.line)
    };
    let stripe = rune::el().size(3.0, letters.high).fill(color);
    let font = letters.smaller(0.88);
    let names = (wide > STRIPE + 1.0 && is_first && blame.begins(line)).then(|| {
        let who = commit.author.split_whitespace().next().unwrap_or_default();
        let (who, when) = if is_new {
            ("You".to_owned(), "now".to_owned())
        } else {
            (who.to_owned(), short_ago(commit.time, now))
        };
        let text = |words: String, ink| rune::text(words).font(font).color(ink).truncate();
        rune::row()
            .grow(1.0)
            .min_w(0.0)
            .shrink()
            .gap(4.0)
            .child(text(who, c.quiet).grow(1.0).min_w(0.0).shrink())
            .child(text(when, c.faint))
    });
    let what = if is_new {
        "Changed here and not committed yet".to_owned()
    } else {
        let short = commit.hash.get(..8).unwrap_or(&commit.hash);
        format!(
            "{}\n{}, {} · {short}",
            commit.subject,
            commit.author,
            ago(commit.time, now)
        )
    };
    let all = whole.child(stripe).children(names);
    let all = look.told(all, &what, &[]);
    let (hash, subject) = (commit.hash.clone(), commit.subject.clone());
    all.on_press(move |app: &mut App, tx: &mut Tx| {
        if !is_new {
            app.commit_menu(id, &hash, &subject, tx);
        }
    })
    .role("button")
    .label(what)
    .tab_index(-1)
}

impl App {
    /// What can be done with the commit of a line.
    fn commit_menu(&mut self, _: Id, hash: &str, subject: &str, tx: &mut Tx) {
        let mut lines = Lines::new();
        lines.head(subject);
        let commit = hash.to_owned();
        lines.line(
            Item::act("Show in History").signed(Some(&icons::HISTORY)),
            move |app, tx| app.show_commit(&commit, tx),
        );
        for (label, words) in [("Copy Commit Name", hash), ("Copy Message", subject)] {
            let words = words.to_owned();
            lines.line(
                Item::act(label).signed(Some(&icons::COPY)),
                move |app, tx| {
                    app.notices.say(maia_text::select::copied(&words));
                    tx.copy(words.clone());
                },
            );
        }
        self.open_menu(lines, None, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_pales_with_the_years() {
        let (new, old) = (Color::BLACK, Color::WHITE);
        let day = 86_400;
        let at = |days: i64| color_of(-days * day, 0, new, old).luminance();
        assert!(at(0) < at(30) && at(30) < at(900));
        assert_eq!(color_of(-9_000 * day, 0, new, old), old);
    }
}
