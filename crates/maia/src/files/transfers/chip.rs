//! The chip at the corner of the window that says how far all jobs are.

use maia_base::say::count;
use maia_ops::{Job, Phase, summary};
use maia_ui::{icons, line, progress, style};
use rune::{El, Tx};

use super::{panel, seen};
use crate::app::App;
use crate::frame::Rect;
use crate::panels::Id;

fn is_asking(app: &App) -> bool {
    app.jobs
        .running
        .iter()
        .any(|it| matches!(it.job.progress().phase, Phase::Asking(_)))
}

/// The sign and the words of the chip, and what is said of it aloud. None when there is nothing to
/// tell.
fn state(app: &App, narrow: bool) -> Option<(El, String, String)> {
    let c = &app.look.colors;
    let jobs: Vec<Job> = seen(app).map(|it| it.job.clone()).collect();
    let problems = app.files.transfers.unseen;
    let sign = |icon, color| rune::icon(icon, 14.0).color(color);
    if is_asking(app) {
        let words = if narrow {
            "Question"
        } else {
            "A question for you"
        };
        Some((
            sign(&icons::CIRCLE_QUESTION_MARK, c.accent_text),
            words.to_owned(),
            "A job has a question".to_owned(),
        ))
    } else if let Some((_, part)) = summary(&jobs) {
        let percent = format!("{:.0}%", part * 100.0);
        let jobs = count(jobs.len(), "job", "jobs");
        let bar = rune::row()
            .w(36.0)
            .child(progress(&app.look, part, c.accent))
            .a11y_hidden();
        let words = if narrow {
            percent.clone()
        } else {
            format!("{jobs} · {percent}")
        };
        Some((bar, words, format!("{jobs}, {percent} done")))
    } else if problems > 0 {
        let words = count(problems, "problem", "problems");
        Some((
            sign(&icons::TRIANGLE_ALERT, c.danger),
            words.clone(),
            format!("{words} with a job"),
        ))
    } else {
        None
    }
}

/// The chip that says how far all jobs are together, or that one has a question or had a problem.
/// Nothing while there is nothing to say. In a `narrow` place it says less.
pub fn chip(app: &App, narrow: bool) -> Option<El> {
    let look = &app.look;
    let c = &look.colors;
    let is_open = panel::is_open(app);
    let (sign, words, spoken) = state(app, narrow)?;
    let chip = rune::row()
        .key("transfers")
        .h(24.0)
        .px(9.0)
        .gap(7.0)
        .items_center()
        .radius(look.corner(12.0))
        .role("button")
        .expanded(is_open)
        .child(sign)
        .child(line(words, style::META, c.ink));
    let chip = look.told(chip, &format!("{spoken}. Show all jobs"), &[]);
    let ground = if is_open { c.press } else { c.field };
    Some(
        look.answers(chip, Some(ground))
            .on_press(|app: &mut App, _: &mut Tx| app.open_transfers()),
    )
}

impl App {
    /// Where the chip is when the panel at the corner has no foot.
    pub fn loose_chip(&self, panels: &[(Id, Rect)]) -> Option<El> {
        let (id, _) = panels.last()?;
        self.panels.get(*id).filter(|it| it.tab().hides_list())?;
        let chip = chip(self, false)?;
        let place = rune::row()
            .pin(None, None, Some(style::GAP + 8.0), Some(style::GAP + 8.0))
            .padding(4.0)
            .child(chip);
        Some(self.look.float(place, style::MENU))
    }
}
