//! How one job is drawn in the panel of all jobs.

use maia_ops::{Clash, Conflict, Job, Phase};
use maia_ui::{Button, IconButton, Kind, Look, icons, line, meter, style, words};
use rune::{Color, Cursor, Drag, El, Phase as Press, TextStyle, Tx};

use super::super::common::GONE_FOR_GOOD;
use super::Ended;
use super::panel::{Moving, Panel, pause};
use crate::app::App;
use crate::find::ask;

/// How high a waiting job is, with the room to the next.
const ROW: f32 = 36.0;
/// Problems of one job that are listed. The rest are counted.
const PROBLEMS: usize = 5;

/// A job at work, paused, or with a question. The keyboard is at it when it is `marked`.
pub fn working(app: &App, job: &Job, marked: bool) -> El {
    let look = &app.look;
    let c = &look.colors;
    let id = job.id;
    let now = job.progress();
    let paused = job.is_paused();
    let asking = match &now.phase {
        Phase::Asking(clash) => Some(clash.clone()),
        _ => None,
    };
    let label = job.label.doing();
    let title = flowing(label.clone(), style::LABEL, c.ink);
    let color = if paused || asking.is_some() {
        c.faint
    } else {
        c.accent
    };
    let pace = upper_first(&now.pace());
    let amount = now.amount();
    let things = Some(now.things()).filter(|things| *things != amount);
    let current = Some(now.current.clone()).filter(|name| !label.contains(name.as_str()));
    let more = (things.as_ref().is_some_and(|it| !it.is_empty()) || current.is_some()).then(|| {
        facts(
            look,
            current.unwrap_or_default(),
            things.unwrap_or_default(),
        )
    });
    let question = asking.map(|clash| question(app, id, &clash));
    let card = rune::col()
        .key(format!("job/{id}"))
        .w_full()
        .py(8.0)
        .gap(4.0);
    // Its ground reaches past the words, which stay where they are.
    let card = if marked {
        card.pl(8.0)
            .pr(6.0)
            .ml(-8.0)
            .mr(-6.0)
            .radius(look.corner(style::CONTROL))
            .fill(c.hover)
    } else {
        card
    };
    card.child(
        rune::row()
            .w_full()
            .gap(2.0)
            .items_center()
            .child(title)
            .child(pause_button(look, id, paused))
            .child(cancel(look, id)),
    )
    .child(meter(look, now.part(), color).a11y_hidden())
    .child(facts(look, pace, amount).mt(2.0))
    .children(more)
    .children(question)
}

/// A line that takes the room there is, and ends in dots where that is too short.
fn flowing(text: String, font: TextStyle, ink: Color) -> El {
    line(text, font, ink).grow(1.0).shrink().min_w(0.0)
}

/// Two small words about a job, one at each end.
fn facts(look: &Look, left: String, right: String) -> El {
    let ink = look.colors.quiet;
    rune::row()
        .w_full()
        .gap(12.0)
        .child(flowing(left, style::META, ink))
        .child(line(right, style::META, ink))
}

fn pause_button(look: &Look, id: u64, paused: bool) -> El {
    let (icon, what) = if paused {
        (&icons::PLAY, "Resume")
    } else {
        (&icons::PAUSE, "Pause")
    };
    IconButton::new(look, format!("job/{id}/pause"), icon, what)
        .size(26.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(job) = app.job(id) {
                pause(job);
            }
        })
        .el()
}

/// What the job asks, with the answers that are given most. The others are in the dialog.
fn question(app: &App, id: u64, clash: &Clash) -> El {
    let look = &app.look;
    let folder = clash.there.parent().map(|folder| app.name_of_path(folder));
    let what = format!(
        "“{}” is already in {}",
        clash.name(),
        folder.unwrap_or_default()
    );
    let gone =
        (!clash.no_trash.is_empty()).then(|| words(GONE_FOR_GOOD, style::META, look.colors.danger));
    let both = ("Keep Both", Conflict::KeepBoth);
    let other = if clash.folders {
        ("Merge", Conflict::Merge)
    } else {
        ("Replace", Conflict::Replace)
    };
    let answers = [both, other, ("Skip", Conflict::Skip)].map(|(label, conflict)| {
        let clash = clash.clone();
        Button::new(look, format!("job/{id}/{label}"), label)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                // The next question comes to the same place, under the second press of a double
                // click.
                let now = tx.clock();
                let is_read = app.dialog_as::<Panel>().is_some_and(|panel| {
                    let before = panel.answered.replace(now);
                    before.is_none_or(|before| now - before >= ask::UNREAD)
                });
                if is_read {
                    app.answer(id, &clash, conflict.clone(), false);
                }
            })
            .el()
    });
    let clash = clash.clone();
    let more = Button::new(look, format!("job/{id}/answer"), "More…")
        .kind(Kind::Plain)
        .on_press(move |app: &mut App, _: &mut Tx| app.ask_clash(id, clash.clone()))
        .el();
    rune::col()
        .w_full()
        .gap(8.0)
        .mt(4.0)
        .child(words(what, style::TEXT, look.colors.ink))
        .children(gone)
        .child(rune::row().gap(8.0).children(answers).child(more))
}

fn cancel(look: &Look, id: u64) -> El {
    IconButton::new(look, format!("job/{id}/cancel"), &icons::X, "Cancel")
        .size(26.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(job) = app.job(id) {
                job.cancel();
            }
        })
        .el()
}

/// Where a waiting job is in the line.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// Its place, from 0.
    pub at: usize,
    /// How many there are.
    pub of: usize,
    /// Whether the keyboard is at it.
    pub marked: bool,
    /// How many places it was carried, while it is.
    pub moving: Option<isize>,
}

/// A job that waits for its turn. It is carried by its row to go sooner or later.
pub fn waiting(look: &Look, job: &Job, place: Place) -> El {
    let c = &look.colors;
    let id = job.id;
    let size = job.progress().bytes.total;
    let size = (size > 0).then(|| line(maia_base::say::size(size), style::META, c.quiet));
    let now = IconButton::new(look, format!("job/{id}/now"), &icons::PLAY, "Start Now")
        .size(26.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(job) = app.job(id) {
                job.start_now();
            }
        })
        .el();
    let grip = rune::row()
        .key(format!("job/{id}/grip"))
        .size(20.0, ROW - 4.0)
        .center()
        .cursor(Cursor::Grab)
        .a11y_hidden()
        .child(rune::icon(&icons::GRIP_VERTICAL, 14.0).color(c.faint))
        .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
            carried(app, id, place, drag);
        });
    let label = format!(
        "{}, {} of {} waiting",
        job.label.doing(),
        place.at + 1,
        place.of
    );
    let row = rune::row()
        .key(format!("job/{id}"))
        .w_full()
        .h(ROW - 4.0)
        .gap(4.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .label(label)
        .role("group")
        .child(grip)
        .child(flowing(job.label.doing(), style::TEXT, c.ink))
        .children(size)
        .child(rune::row().gap(2.0).child(now).child(cancel(look, id)));
    match place.moving {
        #[expect(clippy::cast_precision_loss, reason = "a line is not that long")]
        Some(by) => look
            .float(row, style::CONTROL)
            .offset(0.0, by as f32 * ROW)
            .raise(),
        None if place.marked => row.fill(c.hover),
        None => row,
    }
}

fn carried(app: &mut App, id: u64, place: Place, drag: &mut Drag) {
    let up = -place.at.cast_signed();
    let down = (place.of - 1 - place.at.min(place.of - 1)).cast_signed();
    #[expect(clippy::cast_possible_truncation, reason = "it is held to the line")]
    let by = ((drag.dy / ROW).round() as isize).clamp(up, down);
    let (over, cancelled) = (drag.phase == Press::Up, drag.cancelled());
    if let Some(panel) = app.dialog_as::<Panel>() {
        panel.marked = Some(id);
        panel.moving = (!over && !cancelled).then_some(Moving { id, by });
    }
    if over && !cancelled {
        app.job_carried(id, by);
    }
}

/// A job that is over: what it did, or what went wrong and what can be done about it.
pub fn ended(look: &Look, it: &Ended) -> El {
    let c = &look.colors;
    let id = it.id;
    let failed = !it.problems.is_empty();
    let (icon, color) = if failed {
        (&icons::TRIANGLE_ALERT, c.danger)
    } else if it.cancelled {
        (&icons::X, c.quiet)
    } else {
        (&icons::CHECK, c.quiet)
    };
    let title = if it.cancelled {
        format!("{} was cancelled", it.label.doing())
    } else if failed {
        it.label.failed()
    } else {
        it.label.done()
    };
    let problems = it.problems.iter().map(ToString::to_string);
    let told = problems.chain(it.remarks.iter().map(ToString::to_string));
    let told = told
        .take(PROBLEMS)
        .map(|told| words(told, style::META, c.quiet).selectable(true));
    let all = it.problems.len() + it.remarks.len();
    let more = all.saturating_sub(PROBLEMS) + it.more;
    let more = (more > 0).then(|| {
        let more = maia_base::say::number(more as u64);
        line(format!("and {more} more"), style::META, c.quiet)
    });
    rune::row()
        .key(format!("ended/{id}"))
        .w_full()
        .py(6.0)
        .gap(10.0)
        .items_start()
        .child(rune::icon(icon, 15.0).color(color).mt(1.0))
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(line(title, style::TEXT, c.ink).truncate().w_full())
                .children(told)
                .children(more)
                .children(answers(look, it)),
        )
}

/// What can be done about a job that did not go well.
fn answers(look: &Look, it: &Ended) -> Option<El> {
    let id = it.id;
    let again = it.again.is_some().then(|| {
        Button::new(look, format!("job/{id}/again"), "Try Again")
            .on_press(move |app: &mut App, _: &mut Tx| app.job_again(id))
            .el()
    });
    let refused = it.refused.is_some().then(|| {
        Button::new(look, format!("job/{id}/admin"), "As Administrator…")
            .icon(&icons::SHIELD)
            .on_press(move |app: &mut App, _: &mut Tx| {
                let mut ended = app.files.transfers.ended.iter();
                let errand = ended.find(|it| it.id == id);
                if let Some(errand) = errand.and_then(|it| it.refused.clone()) {
                    app.ask_administrator(errand);
                }
            })
            .el()
    });
    (again.is_some() || refused.is_some()).then(|| {
        rune::row()
            .gap(8.0)
            .mt(4.0)
            .children(again)
            .children(refused)
    })
}

fn upper_first(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
