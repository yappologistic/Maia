//! The question what becomes of something whose name is taken where it goes. Each answer says
//! what will happen. Left unanswered, the job waits and can be answered from its card.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

use maia_base::files::free_name;
use maia_base::names::shown;
use maia_base::time::{self, Room};
use maia_base::words::THE_BIN;
use maia_base::{paths, say};
use maia_fs::kind::Kind as About;
use maia_ops::{Answer, Clash, Conflict};
use maia_ui::{Button, Dialog as Sheet, Kind, Look, TextField, badge, check, line, style, words};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use super::common::{GONE_FOR_GOOD, labelled, sign, to_be_typed};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::find::ask;
use crate::jobs::Asked;
use crate::keys;
use crate::rename::wrong_name;

const NAME: &str = "taken/name";
/// The side of the sign of each of the two.
const SIGN: f32 = 40.0;
/// The side of the pictures, which stand beside each other.
const PICTURE: f32 = 150.0;
/// The same in a window lower than this: the answers are what has to be seen.
const SMALL_PICTURE: f32 = 72.0;
const LOW: f32 = 640.0;

/// What is known of one of the two.
#[derive(Clone, Copy, Debug)]
struct Side {
    folder: bool,
    size: u64,
    modified: Option<SystemTime>,
}

impl Side {
    /// When it was changed, in seconds.
    fn changed(self) -> Option<i64> {
        self.modified.map(time::seconds)
    }
}

fn look_at(path: &Path) -> Option<Side> {
    let about = path.symlink_metadata().ok()?;
    Some(Side {
        folder: about.is_dir(),
        size: about.len(),
        modified: about.modified().ok(),
    })
}

/// What the disk says about a question.
#[derive(Clone, Debug, Default)]
struct Seen {
    /// The one coming and the one there.
    sides: [Option<Side>; 2],
    /// The name the one coming would get beside the one there.
    free: String,
}

/// Seconds between two dates that count as the same: some disks keep no finer ones.
const SAME: i64 = 2;

/// Keys answer the question only once it was there for this many seconds. It comes up by itself,
/// and what is typed then was meant for something else.
const UNREAD: f64 = 1.0;

/// The question that is open.
pub struct Taken {
    job: u64,
    clash: Clash,
    /// The same answer for all the others.
    all: bool,
    /// The name it is given instead, while that is typed.
    name: Option<TextEdit>,
    seen: Seen,
    looking: Option<Receiver<Seen>>,
    /// When it came on screen, on the window's clock.
    since: Option<f64>,
}

/// An answer that can be chosen.
struct Choice {
    key: &'static str,
    /// What chooses it as well.
    letter: &'static str,
    label: &'static str,
    /// What will happen.
    what: String,
    /// Whether what is there now cannot be brought back then.
    is_final: bool,
    answer: Conflict,
}

impl Taken {
    fn choices(&self) -> Vec<Choice> {
        let mut all = vec![Choice {
            key: "both",
            letter: "K",
            label: "Keep Both",
            what: self.what_becomes_of_both(),
            is_final: false,
            answer: Conflict::KeepBoth,
        }];
        let is_kept = self.clash.no_trash.is_empty();
        if self.clash.folders {
            all.push(Choice {
                key: "merge",
                letter: "M",
                label: "Merge",
                what: if is_kept {
                    format!(
                        "What is in the folder goes into the one there. Files there with the same \
                         name go to {THE_BIN}"
                    )
                } else {
                    format!("What is in the folder goes into the one there. {GONE_FOR_GOOD}")
                },
                is_final: !is_kept,
                answer: Conflict::Merge,
            });
        }
        all.push(Choice {
            key: "replace",
            letter: "R",
            label: "Replace",
            what: if is_kept {
                format!("The one there goes to {THE_BIN}")
            } else {
                GONE_FOR_GOOD.to_owned()
            },
            is_final: !is_kept,
            answer: Conflict::Replace,
        });
        if !self.clash.folders {
            all.push(Choice {
                key: "newer",
                letter: "N",
                label: "Replace If Newer",
                what: if is_kept {
                    format!(
                        "The one there goes to {THE_BIN} if the one coming was changed later, else \
                         nothing happens"
                    )
                } else {
                    format!(
                        "Nothing happens unless the one coming was changed later. {GONE_FOR_GOOD}"
                    )
                },
                is_final: !is_kept,
                answer: Conflict::ReplaceOlder,
            });
        }
        all.push(Choice {
            key: "skip",
            letter: "S",
            label: "Skip",
            what: "The one there stays, and the one coming stays where it is".to_owned(),
            is_final: false,
            answer: Conflict::Skip,
        });
        all
    }

    fn what_becomes_of_both(&self) -> String {
        let free = &self.seen.free;
        if self.all && self.clash.others > 0 {
            "Each one coming gets a number after its name".to_owned()
        } else if free.is_empty() {
            "The one coming gets a number after its name".to_owned()
        } else {
            format!("The one coming becomes “{}”", shown(free))
        }
    }

    /// Whether what is on the two tells them apart: photographs, films and printed pages.
    fn is_pictured(&self) -> bool {
        let kind = About::of(self.clash.name().as_bytes(), false, false);
        !self.clash.folders && matches!(kind, About::Picture | About::Video | About::Pdf)
    }

    /// The two that have the name. Their pictures are beside each other, to be compared.
    fn sides(&self, app: &App, side: f32) -> El {
        let sides = if self.is_pictured() {
            rune::row().gap(12.0)
        } else {
            rune::col()
        };
        sides
            .w_full()
            .child(self.side(app, "Coming from", &self.clash.from, 0, side))
            .child(self.side(app, "Now in", &self.clash.there, 1, side))
    }

    /// One of the two: its sign, where it is, and what tells it from the other.
    fn side(&self, app: &App, label: &str, path: &Path, at: usize, picture: f32) -> El {
        let look = &app.look;
        let c = &look.colors;
        let this = self.seen.sides.get(at).copied().flatten();
        let other = self.seen.sides.get(1 - at).copied().flatten();
        let newer = this.zip(other).is_some_and(|(this, other)| {
            let dates = this.changed().zip(other.changed());
            dates.is_some_and(|(this, other)| this - other >= SAME)
        });
        let larger = this
            .zip(other)
            .is_some_and(|(this, other)| !this.folder && this.size > other.size);
        let marks = [(newer, "Newer"), (larger, "Larger")];
        let marks = marks
            .into_iter()
            .filter(|(is, _)| *is)
            .map(|(_, word)| badge(look, word, c.accent_text));
        let facts = this.map_or_else(String::new, |side| facts(app, side));
        let folder = paths::above(path);
        let place = app.name_of_path(folder);
        let is_folder = this.is_some_and(|side| side.folder) || self.clash.folders;
        let sign = || sign(look, path, is_folder, SIGN);
        let told = rune::col()
            .min_w(0.0)
            .gap(1.0)
            .child(
                rune::row()
                    .w_full()
                    .gap(6.0)
                    .items_center()
                    .child(
                        line(format!("{label} {place}"), style::LABEL, c.ink)
                            .truncate()
                            .shrink()
                            .min_w(0.0),
                    )
                    .children(marks),
            )
            .child(line(facts, style::META, c.quiet).truncate().w_full());
        if !self.is_pictured() {
            return rune::row()
                .w_full()
                .h(48.0)
                .gap(12.0)
                .items_center()
                .child(sign())
                .child(told.grow(1.0).shrink());
        }
        let seen = this.and_then(|side| app.picture_of(path, side.modified, picture));
        let ground = rune::row()
            .w_full()
            .h(picture + 16.0)
            .center()
            .radius(look.corner(style::CONTROL))
            .fill(c.field)
            .child(seen.unwrap_or_else(sign));
        rune::col()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .gap(8.0)
            .child(ground)
            .child(told.w_full())
    }

    /// The field for another name, and what is wrong with what is in it.
    fn naming(look: &Look, edit: &TextEdit) -> Vec<El> {
        let wrong = wrong_name(&edit.text);
        let field = TextField::new(look, NAME, edit, "New name")
            .first()
            .wrong(wrong.is_some())
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| it.name.get_or_insert_default()),
                |_: &mut App, _: &mut Tx| {},
                |app: &mut App, _: &mut Tx| app.answer_name(),
            );
        let why = wrong.map(|why| words(why, style::TEXT, look.colors.danger));
        std::iter::once(labelled(look, "New name", 72.0, field))
            .chain(why)
            .collect()
    }
}

/// How large it is, and from when.
fn facts(app: &App, side: Side) -> String {
    let date = side.changed();
    let date = date.map(|at| app.dated(at, Room::Wide));
    let size = (!side.folder).then(|| say::size(side.size));
    let facts: Vec<String> = size.into_iter().chain(date).collect();
    facts.join(" · ")
}

/// One answer: its letter, its name and what will happen.
fn choice(look: &Look, choice: Choice, first: bool) -> El {
    let Choice {
        key,
        letter,
        label,
        what,
        is_final,
        answer,
    } = choice;
    let c = &look.colors;
    let letter = rune::row()
        .size(22.0, 22.0)
        .center()
        .radius(look.corner(style::TINY))
        .fill(if first { c.accent } else { c.press })
        .child(line(
            letter,
            style::SMALL,
            if first { c.on_accent } else { c.ink },
        ))
        .a11y_hidden();
    // Who answers this often no longer reads it, so what cannot be taken back looks different.
    let ink = if is_final {
        c.danger
    } else {
        look.quiet_on(look.answer_ground())
    };
    // Return takes the first, which loses nothing.
    let row = if first {
        rune::row().autofocus()
    } else {
        rune::row()
    };
    let row = row
        .key(format!("taken/{key}"))
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .label(format!("{label}. {what}"))
        .child(letter)
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(line(label, style::LABEL, c.ink))
                .child(words(what, style::META, ink)),
        );
    look.outlined(look.answers(row, Some(look.answer_ground())))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // The next question comes where this one was, under the second press of a double click.
            let is_read = app
                .dialog_as::<Taken>()
                .is_some_and(|it| it.age(tx) >= ask::UNREAD);
            if is_read {
                app.answer_clash(answer.clone());
            }
        })
}

impl Dialog for Taken {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let clash = &self.clash;
        let title = format!("“{}” is already there", clash.name());
        let running = app.jobs.running.iter().find(|it| it.job.id == self.job);
        let doing = running.map(|it| it.job.label.doing()).unwrap_or_default();
        let is_low = cx.window_size().1 < LOW;
        let sides = self.sides(app, if is_low { SMALL_PICTURE } else { PICTURE });
        let sheet = Sheet::new(look, "taken", title)
            .about(doing)
            .width(500.0)
            .alert();
        let sheet = if let Some(edit) = &self.name {
            sheet
                .body(std::iter::once(sides).chain(Self::naming(look, edit)))
                .foot([
                    Button::new(look, "taken/back", "Back")
                        .on_press(|app: &mut App, _: &mut Tx| app.name_clash(false))
                        .el(),
                    Button::new(look, "taken/use", "Use This Name")
                        .kind(Kind::Main)
                        .off(wrong_name(&edit.text).is_some())
                        .on_press(|app: &mut App, _: &mut Tx| app.answer_name())
                        .el(),
                ])
        } else {
            let choices = self.choices().into_iter().enumerate();
            let choices = choices.map(|(at, it)| choice(look, it, at == 0));
            let choices = rune::col().w_full().gap(4.0).children(choices);
            let others = (clash.others > 0).then(|| self.for_all(look));
            sheet
                .body([sides, choices].into_iter().chain(others))
                .foot([
                    Button::new(look, "taken/stop", "Stop the Job")
                        .on_press(|app: &mut App, _: &mut Tx| app.stop_clash())
                        .el(),
                    rune::spacer(),
                    Button::new(look, "taken/rename", "Another Name…")
                        .off(self.all && clash.others > 0)
                        .on_press(|app: &mut App, tx: &mut Tx| {
                            app.name_clash(true);
                            tx.focus_when_shown(NAME, false);
                        })
                        .el(),
                ])
        };
        sheet.el(|app: &mut App, _: &mut Tx| app.leave_clash())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if self.name.is_some() {
            if event.key == Key::Escape {
                self.name = None;
                return News::Some;
            }
            return News::None;
        }
        // Return and the space bar would press the button that has the keyboard.
        let answers = matches!(
            event.key,
            Key::Text(_) | Key::Enter | Key::Function(2) | Key::Command(_)
        );
        if answers && self.age(tx) < UNREAD {
            return News::Some;
        }
        if event.key == Key::Function(2) && !(self.all && self.clash.others > 0) {
            self.name = Some(self.another_name());
            tx.focus_when_shown(NAME, false);
            return News::Some;
        }
        let Key::Text(letter) = &event.key else {
            return News::None;
        };
        if !keys::types(event.mods) {
            return News::None;
        }
        let letter = letter.to_uppercase();
        if letter == "A" && self.clash.others > 0 {
            self.all = !self.all;
            return News::Some;
        }
        let chosen = self.choices().into_iter().find(|it| it.letter == letter);
        let Some(chosen) = chosen else {
            return News::None;
        };
        self.answer(app, chosen.answer);
        News::Close
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        self.since.get_or_insert(tx.clock());
        // Cancelled from elsewhere, or answered by the job itself.
        if !app.jobs.running.iter().any(|it| it.job.id == self.job) {
            return News::Close;
        }
        let Some(seen) = self.looking.as_ref().and_then(|it| it.try_recv().ok()) else {
            return News::None;
        };
        (self.seen, self.looking) = (seen, None);
        if self.is_pictured() {
            let both = [&self.clash.from, &self.clash.there];
            let both = both.into_iter().zip(self.seen.sides);
            let files = both.filter_map(|(path, side)| Some((path.clone(), side?.modified)));
            app.want_over(files.collect(), PICTURE);
        }
        News::Some
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.looking.is_some()
    }
}

impl Taken {
    /// Seconds since it came on screen.
    fn age(&self, tx: &Tx) -> f64 {
        self.since.map_or(0.0, |since| tx.clock() - since)
    }

    fn answer(&self, app: &mut App, conflict: Conflict) {
        let for_all = self.all && self.clash.others > 0;
        app.answer(self.job, &self.clash, conflict, for_all);
    }

    /// The name to begin with when another is typed. Its extension is not chosen, so it stays.
    fn another_name(&self) -> TextEdit {
        let name = match self.seen.free.as_str() {
            "" => super::common::true_name(&self.clash.there).into_owned(),
            free => free.to_owned(),
        };
        to_be_typed(name, self.clash.folders)
    }

    fn for_all(&self, look: &Look) -> El {
        let c = &look.colors;
        let others = say::count(self.clash.others, "other name", "other names");
        let verb = if self.clash.others == 1 { "is" } else { "are" };
        let label = format!("Do the same for the {others} that {verb} taken");
        let row = rune::row()
            .key("taken/all")
            .w_full()
            .px(12.0)
            .py(6.0)
            .gap(12.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("checkbox")
            .label(label.clone())
            .checked(self.all)
            .child(
                rune::row()
                    .w(22.0)
                    .center()
                    .child(check(look, self.all, false)),
            )
            .child(
                words(label, style::TEXT, c.ink)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
        look.answers(row, None)
            .on_press(|app: &mut App, _: &mut Tx| {
                if let Some(it) = app.dialog_as::<Self>() {
                    it.all = !it.all;
                }
            })
    }
}

impl App {
    /// Asks what happens to something of the job `job` whose name is taken.
    pub fn ask_clash(&mut self, job: u64, clash: Clash) {
        let (from, there): (PathBuf, PathBuf) = (clash.from.clone(), clash.there.clone());
        let looking = self.engines.errand(move || {
            let folder = paths::above(&there);
            let name = there.file_name().unwrap_or_default();
            Seen {
                free: super::common::true_name(&free_name(folder, name)).into_owned(),
                sides: [look_at(&from), look_at(&there)],
            }
        });
        self.show(Taken {
            job,
            clash,
            all: false,
            name: None,
            seen: Seen::default(),
            looking: Some(looking),
            since: None,
        });
    }

    /// Answers the question of the job `job` about `clash`, and `for_all` those that follow.
    pub fn answer(&mut self, job: u64, clash: &Clash, conflict: Conflict, for_all: bool) {
        let mut running = self.jobs.running.iter_mut();
        if let Some(running) = running.find(|it| it.job.id == job) {
            running.asked = Asked::Answered(clash.from.clone());
            running.job.answer(Answer { conflict, for_all });
        }
    }

    fn answer_clash(&mut self, conflict: Conflict) {
        let Some(dialog) = self.over.dialog.take() else {
            return;
        };
        let any: &dyn std::any::Any = dialog.as_ref();
        if let Some(taken) = any.downcast_ref::<Taken>() {
            taken.answer(self, conflict);
        }
    }

    fn answer_name(&mut self) {
        let name = self
            .dialog_as::<Taken>()
            .and_then(|it| it.name.as_ref())
            .map(|edit| edit.text.clone());
        if let Some(name) = name.filter(|name| wrong_name(name).is_none()) {
            self.answer_clash(Conflict::Rename(name.into()));
        }
    }

    /// Lets another name be typed, or goes back to the choices.
    pub(super) fn name_clash(&mut self, on: bool) {
        if let Some(it) = self.dialog_as::<Taken>() {
            it.name = on.then(|| it.another_name());
        }
    }

    fn stop_clash(&mut self) {
        let job = self.dialog_as::<Taken>().map(|it| it.job);
        self.close_dialog();
        if let Some(running) = self.jobs.running.iter().find(|it| Some(it.job.id) == job) {
            running.job.cancel();
        }
    }

    /// Closes the question. The job goes on waiting for its answer, which its card asks for.
    fn leave_clash(&mut self) {
        let left = self
            .dialog_as::<Taken>()
            .map(|it| (it.job, it.clash.from.clone()));
        self.close_dialog();
        let Some((job, from)) = left else { return };
        let mut running = self.jobs.running.iter_mut();
        if let Some(running) = running.find(|it| it.job.id == job) {
            running.asked = Asked::Left(from);
        }
    }
}
