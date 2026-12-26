//! A file as it was at a commit.

use std::path::PathBuf;

use maia_base::{Wake, say};
use maia_git::Repository;
use maia_git::changed::{Change, ChangedFile};
use maia_git::commit::{Between, Contents, Text, contents};
use maia_git::job::Job;
use maia_ui::{IconButton, icons, line, spinner, style};
use rune::{El, ScrollSpec, TextStyle, Tx, WheelEvent};

use super::finished;
use super::head::late;
use super::rows::sign;
use crate::app::App;
use crate::git::code::{self, Tint};
use crate::git::diff::{self, HIGH, Shot, shifted};
use crate::git::naming::short;
use crate::git::page::{reader_mut, reader_of};
use crate::panels::Id;

/// The width of a letter in the font of code, and of a digit of the numbers beside it.
const LETTER: f32 = 7.52;
const DIGIT: f32 = 6.62;

enum Held {
    Text(Text, Vec<Vec<Tint>>, usize),
    Picture(Shot),
    Nothing(String),
}

/// A file as it was.
pub struct AsOf {
    path: PathBuf,
    /// The commit, and whether it deleted the file, which is shown as it was before.
    hash: String,
    is_before: bool,
    held: Option<Held>,
    reading: Option<Job<Held>>,
    wraps: bool,
    across: f32,
}

fn read(repository: &Repository, between: &Between, file: &ChangedFile) -> Held {
    match contents(repository, between, file) {
        Ok(Contents::Text(text)) => {
            let lines = 0..text.len();
            let tints = code::tints(&file.path, lines.clone().map(|at| text.line(at)));
            let widest = lines.map(|at| text.line(at).chars().count()).max();
            Held::Text(text, tints, widest.unwrap_or(0))
        }
        Ok(Contents::Picture(bytes)) => Shot::of(&bytes).map_or_else(
            || Held::Nothing("This picture can't be shown".into()),
            Held::Picture,
        ),
        Ok(Contents::Nothing(nothing)) => Held::Nothing(nothing.to_string()),
        Err(why) => Held::Nothing(say::error(&why)),
    }
}

impl AsOf {
    /// Reads `file` as of the new side of `between`, the commit `hash`.
    pub(super) fn new(
        of: &Repository,
        wake: &Wake,
        between: Between,
        file: ChangedFile,
        hash: String,
    ) -> Self {
        let repository = of.clone();
        let path = file.path.clone();
        let is_before = file.change == Change::Deleted;
        let job = Job::ask("as of", wake, move |cancel| {
            read(&repository.until(cancel), &between, &file)
        });
        Self {
            path,
            hash,
            is_before,
            held: None,
            reading: Some(job),
            wraps: false,
            across: 0.0,
        }
    }

    pub(super) fn poll(&mut self) -> bool {
        let held = finished(&mut self.reading);
        let is_new = held.is_some();
        self.held = held.or(self.held.take());
        is_new
    }

    #[cfg(any(test, feature = "pictures"))]
    pub(super) fn is_busy(&self) -> bool {
        self.reading.is_some()
    }

    pub(super) fn wrap(&mut self) {
        self.wraps = !self.wraps;
        self.across = 0.0;
    }

    /// The key of the viewport.
    pub(super) fn key(id: Id) -> String {
        format!("git/{id}/as-of")
    }

    pub(super) fn bar(&self, app: &App, id: Id, bar: El) -> El {
        let look = &app.look;
        let c = &look.colors;
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        let of = if self.is_before { "before" } else { "as of" };
        let wrap = matches!(self.held, Some(Held::Text(..))).then(|| {
            IconButton::new(
                look,
                format!("git/{id}/wrap"),
                &icons::WRAP_TEXT,
                "Wrap Long Lines",
            )
            .on(self.wraps)
            .on_press(move |app: &mut App| {
                let as_of = reader_mut(app, id).and_then(|reader| reader.as_of.as_mut());
                if let Some(as_of) = as_of {
                    as_of.wrap();
                }
            })
            .el()
        });
        let sign = sign(&self.path);
        bar.gap(8.0)
            .child(super::bar::back(look, id))
            .child(rune::icon(sign.icon, 16.0).color(sign.color(look)))
            .child(
                line(name.to_string_lossy().into_owned(), style::SECTION, c.ink)
                    .truncate_middle()
                    .shrink()
                    .min_w(48.0),
            )
            .child(line(
                format!("{of} {}", short(&self.hash)),
                style::META,
                c.quiet,
            ))
            .child(rune::el().grow(1.0))
            .children(wrap)
    }

    pub(super) fn view(&self, app: &App, id: Id, room: [f32; 2]) -> El {
        let look = &app.look;
        let place = rune::col().size(room[0], room[1]);
        match &self.held {
            None => place
                .center()
                .child(late(look, spinner(look, 18.0, look.colors.quiet))),
            Some(Held::Nothing(why)) => {
                place.child(maia_ui::empty(look, &icons::FILE, why.clone(), "", None))
            }
            Some(Held::Picture(shot)) => place.child(diff::pictures(
                look,
                &[None, Some(shot.clone())],
                (room[1] - 72.0).max(120.0),
            )),
            Some(Held::Text(text, _, widest)) => {
                let digits = text.len().max(1).ilog10() as f32 + 1.0;
                let beyond = *widest as f32 * LETTER + digits * DIGIT + 52.0 - room[0];
                let rows = rune::col()
                    .key("rows")
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .virtual_rows(
                        text.len() + usize::from(text.is_cut),
                        HIGH,
                        |_: &App, at| at.to_string().into(),
                        move |app: &App, at| {
                            let reader = reader_of(app, id);
                            match reader.and_then(|reader| reader.as_of.as_ref()) {
                                Some(as_of) => as_of.row(app, at),
                                None => rune::el().h(HIGH),
                            }
                        },
                    );
                place
                    .key(Self::key(id))
                    .scroll(ScrollSpec::default())
                    .py(8.0)
                    .child(rows)
                    .on_wheel(move |app: &mut App, wheel: WheelEvent, _: &mut Tx| {
                        let wheel = app.wheel_way(wheel);
                        let by = if wheel.mods.shift {
                            -wheel.dy
                        } else {
                            -wheel.dx
                        };
                        let is_across = by.abs() > wheel.dy.abs() || wheel.mods.shift;
                        let as_of = reader_mut(app, id).and_then(|reader| reader.as_of.as_mut());
                        let Some(as_of) = as_of.filter(|it| is_across && !it.wraps) else {
                            return false;
                        };
                        as_of.across = (as_of.across + by).clamp(0.0, beyond.max(0.0));
                        true
                    })
            }
        }
    }

    fn row(&self, app: &App, at: usize) -> El {
        let look = &app.look;
        let c = &look.colors;
        let Some(Held::Text(text, tints, _)) = &self.held else {
            return rune::el().h(HIGH);
        };
        if at >= text.len() {
            return diff::note(look, "The rest is not shown: this file is very long");
        }
        let digits = text.len().max(1).ilog10() as f32 + 1.0;
        let number = TextStyle {
            size: 11.0,
            ..style::CODE.lh(HIGH)
        };
        let number = rune::text((at + 1).to_string())
            .font(number)
            .color(c.quiet)
            .align(rune::Align::End)
            .w((digits * DIGIT).ceil())
            .mr(16.0)
            .nowrap()
            .a11y_hidden();
        let tints = tints.get(at).map_or(&[][..], Vec::as_slice);
        let words = rune::rich(
            text.line(at).to_owned(),
            code::spans(look, tints, &[], c.good),
        );
        let words = words.font(style::CODE.lh(HIGH)).color(c.ink);
        rune::row()
            .w_full()
            .min_h(HIGH)
            .pl(16.0)
            .child(number)
            .child(shifted(words, self.across, self.wraps))
    }
}
