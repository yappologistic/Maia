//! Find Duplicates: files with the same contents below a folder, of which all but one can go.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_base::bin;
use maia_base::names::shown;
use maia_base::say;
use maia_base::time::Room;
use maia_base::words::{BIN, THE_BIN};
use maia_base::work::{Cancel, CancelOnDrop};
use maia_find::dupes::{Checked, Duplicates, check as compare};
use maia_ops::Task;
use maia_ui::{
    Button, Dialog as Sheet, Inks, Kind, check_in_line, icons, line, meter, spinner, style,
};
use rune::{Cx, El, Key, KeyEvent, Tx};

use super::ask::{self, Ask, Return};
use super::name_of;
use super::rows::{self, ONE, nothing, row, rows_alone, status, step};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::files::sign;

const LIST: &str = "duplicates/list";
const HEAD: f32 = 36.0;

pub(super) struct Sheets {
    root: PathBuf,
    found: Duplicates,
    lines: Vec<Line>,
    at: usize,
    ask: Option<Ask>,
    refused: Option<String>,
    /// The copies compared byte for byte just before they go.
    sure: Option<(Receiver<Checked>, CancelOnDrop)>,
}

/// A row: the set at this place, or a copy of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Set(usize),
    Copy(usize, usize),
}

pub(super) fn open(app: &mut App, root: PathBuf) {
    let found = Duplicates::start(root.clone(), app.engines.bell.wake());
    app.show(Sheets {
        root,
        found,
        lines: Vec::new(),
        at: 0,
        ask: None,
        refused: None,
        sure: None,
    });
}

#[cfg(any(test, feature = "pictures"))]
impl Sheets {
    /// Waits until all is found, and checks all but one of each; `asks` whether they should go.
    pub(super) fn ready(app: &mut App, asks: bool) {
        let Some(it) = app.dialog_as::<Self>() else {
            return;
        };
        super::scenes::until(|| {
            it.found.poll();
            it.found.done()
        });
        it.lay();
        if asks {
            it.extras();
            it.ask(0.0);
        }
    }
}

impl Sheets {
    fn path(&self, at: usize) -> Option<&PathBuf> {
        let Some(Line::Copy(set, copy)) = self.lines.get(at) else {
            return None;
        };
        Some(&self.found.sets.get(*set)?.files.get(*copy)?.path)
    }

    fn lay(&mut self) {
        let here = self.path(self.at).cloned();
        self.lines.clear();
        for (set, found) in self.found.sets.iter().enumerate() {
            self.lines.push(Line::Set(set));
            let copies = (0..found.files.len()).map(|copy| Line::Copy(set, copy));
            self.lines.extend(copies);
        }
        let same = |at: &usize| self.path(*at) == here.as_ref();
        let place = here.as_ref().and_then(|_| (0..self.lines.len()).find(same));
        self.at = place.unwrap_or(usize::from(!self.lines.is_empty()));
    }

    fn toggle(&mut self, at: usize) -> News {
        self.at = at;
        if let Some(path) = self.path(at).cloned() {
            self.found.toggle(&path);
        }
        self.changed()
    }

    fn extras(&mut self) -> News {
        self.found.toggle_extras();
        self.changed()
    }

    fn changed(&mut self) -> News {
        (self.ask, self.refused) = (None, None);
        News::Some
    }

    fn ask(&mut self, now: f64) -> News {
        if self.found.checked.is_empty() || self.sure.is_some() {
            return News::None;
        }
        self.refused = self.found.refusal();
        if self.refused.is_some() {
            return News::Some;
        }
        let mut checked = self.found.checked.iter();
        let what = match (checked.next(), checked.next()) {
            (Some(one), None) => format!("“{}”", name_of(one)),
            _ => say::count(self.found.checked.len(), "file", "files"),
        };
        let size = say::size(self.found.checked_size());
        self.ask = Some(Ask {
            words: format!("Move {what} ({size}) to {THE_BIN}?"),
            about: "Each is compared once more with a copy that stays.".into(),
            yes: concat!("Move to ", bin!()),
            for_good: false,
            is_red: false,
            since: now,
        });
        News::Some
    }

    fn go(&mut self, app: &App) -> News {
        if self.ask.take().is_none() {
            return News::None;
        }
        let (picks, cancel) = (self.found.chosen(), Cancel::new());
        let stop = CancelOnDrop(cancel.clone());
        let sure = app.engines.long_errand(move || compare(&picks, &cancel));
        self.sure = Some((sure, stop));
        News::Some
    }

    fn foot(&self, app: &App, narrow: bool) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        if let Some(ask) = &self.ask {
            return ask::foot(
                look,
                "duplicates",
                ask,
                narrow,
                rows::on_and_back(LIST, |it: &mut Self, app, _| it.go(app)),
                rows::on_and_back(LIST, |it: &mut Self, _, _| it.changed()),
            );
        }
        if self.sure.is_some() {
            let ring = spinner(look, 14.0, c.quiet);
            return vec![ring, status(look, "Comparing them once more…")];
        }
        let some = !self.found.checked.is_empty();
        let label = if some {
            format!("Move {} to {BIN}", say::size(self.found.checked_size()))
        } else {
            concat!("Move to ", bin!()).into()
        };
        let told = match &self.refused {
            Some(why) => line(why.clone(), style::META, c.danger)
                .role("alert")
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
            None => status(look, self.found.status()),
        };
        vec![
            told,
            Button::new(look, "duplicates/extras", "Check the Extras")
                .help(
                    "All but the oldest of each",
                    vec!["Ctrl".into(), "A".into()],
                )
                .off(self.found.sets.is_empty())
                .on_press(rows::on(|it: &mut Self, _, _| it.extras()))
                .el(),
            Button::new(look, "duplicates/trash", label)
                .kind(Kind::Main)
                .off(!some)
                .on_press(rows::on_and_back(LIST, |it: &mut Self, _, tx| {
                    it.ask(tx.clock())
                }))
                .el(),
        ]
    }
}

impl Dialog for Sheets {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.lines.len();
        let list = if count > 0 {
            rows_alone(app, LIST, count, self.at, high, one)
        } else if self.found.done() {
            rows::nothing_alone(LIST, nothing(look, "No duplicates here"))
        } else {
            rows::nothing_alone(LIST, nothing(look, "Files of the same size are compared…"))
        };
        let progress = self.found.progress();
        let bar = (!self.found.done() && progress.to_compare > 0).then(|| {
            let share = progress.compared as f32 / progress.to_compare as f32;
            rune::row()
                .w_full()
                .px(20.0)
                .pb(10.0)
                .child(meter(look, share, look.colors.accent).grow(1.0))
        });
        Sheet::new(look, "duplicates", "Duplicate files")
            .about(format!(
                "In {}. The oldest copy in each set is the one to keep. Checked copies go to \
                 {THE_BIN}.",
                app.place_words(&self.root, "your home folder")
            ))
            .icon(&icons::COPY)
            .width(760.0)
            .flush()
            .body(bar.into_iter().chain([maia_ui::hairline(look), list]))
            .foot(self.foot(app, rows::wide(cx) < rows::NARROW))
            .el(rows::on(|it: &mut Self, _, _| ask::close(&mut it.ask)))
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if self.sure.is_some() {
            return News::None;
        }
        if event.key == Key::Escape && self.ask.take().is_some() {
            return News::Some;
        }
        let count = self.lines.len();
        if count > 0 && step(&mut self.at, count, event, true) {
            // The heading of a set is passed over; the first line is always one.
            if matches!(self.lines.get(self.at), Some(Line::Set(_))) {
                self.at = match event.key {
                    Key::Up if self.at == 0 => count - 1,
                    Key::Up => self.at - 1,
                    _ => self.at + 1,
                };
            }
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if event.is_command('a') {
            return self.extras();
        }
        if rows::is_space(event, tx) {
            return self.toggle(self.at);
        }
        if rows::is_return(event, tx) {
            return match &self.ask {
                Some(ask) => match ask.on_return(tx) {
                    Return::Unread => News::Some,
                    Return::Yes => self.go(app),
                    Return::No => ask::close(&mut self.ask),
                },
                None => self.ask(tx.clock()),
            };
        }
        News::None
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        !self.found.done() || self.sure.is_some()
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        if let Some((sure, _)) = &self.sure {
            let Ok(checked) = sure.try_recv() else {
                return News::None;
            };
            app.clear_copies(checked);
            return News::Close;
        }
        let before = (self.found.done(), self.found.progress());
        if self.found.poll() {
            if self.lines.is_empty() {
                rows::take_keyboard(tx, LIST);
            }
            self.lay();
        } else if (self.found.done(), self.found.progress()) == before {
            return News::None;
        }
        tx.instant();
        News::Some
    }
}

impl App {
    fn clear_copies(&mut self, Checked { ready, left }: Checked) {
        if let Some((first, why)) = left.first() {
            let name = name_of(first);
            let more = left.len() - 1;
            let more = if more > 0 {
                format!(", and {}", say::count(more, "other", "others"))
            } else {
                String::new()
            };
            self.notices
                .complain(format!("Left {name} where it is{more}: {why}"));
        }
        if ready.is_empty() {
            return;
        }
        let what = say::count(ready.len(), "copy", "copies");
        let done = format!("Moved {what} to {THE_BIN}");
        self.start(Task::Trash(ready), Some(done));
    }
}

fn high(app: &App, at: usize) -> f32 {
    let it = app.dialog_ref::<Sheets>();
    match it.and_then(|it| it.lines.get(at)) {
        Some(Line::Set(_)) => HEAD,
        _ => ONE,
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Sheets>() else {
        return rune::el();
    };
    let look = &app.look;
    let c = &look.colors;
    let (set, copy) = match it.lines.get(at) {
        Some(Line::Set(set)) => (it.found.sets.get(*set), None),
        Some(Line::Copy(set, copy)) => (it.found.sets.get(*set), Some(*copy)),
        None => (None, None),
    };
    let Some(set) = set else {
        return rune::el();
    };
    let Some(copy) = copy.and_then(|copy| set.files.get(copy)) else {
        let name = set.first().map(name_of).unwrap_or_default();
        let copies = say::count(set.files.len(), "copy", "copies");
        let about = format!("{copies} · {} each", say::size(set.size));
        return rune::row()
            .h(HEAD)
            .px(10.0)
            .pb(6.0)
            .gap(8.0)
            .items_end()
            .child(
                line(name, style::LABEL, c.ink)
                    .role("heading")
                    .truncate_middle(),
            )
            .child(line(about, style::META, c.quiet));
    };
    let here = at == it.at;
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    let on = it.found.checked.contains(&copy.path);
    let below = match copy.path.strip_prefix(&it.root) {
        Ok(below) => shown(below),
        Err(_) => app.short(&copy.path),
    };
    let kept =
        (set.first() == Some(copy.path.as_path())).then(|| line("oldest", style::META, faint));
    let date = app.dated(copy.modified, Room::Wide);
    row(look, ONE, here)
        .role("checkbox")
        .checked(on)
        .child(check_in_line(look, on, false))
        .child(sign(look, &copy.path, false, 16.0))
        .child(
            line(below, style::TEXT, ink)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(kept)
        .child(line(date, style::META, faint))
        .on_press(rows::on(move |it: &mut Sheets, _, _| it.toggle(at)))
}
