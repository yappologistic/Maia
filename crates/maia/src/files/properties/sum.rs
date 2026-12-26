//! The checksum of a file, worked out or compared with one that is pasted.

use std::sync::mpsc::Receiver;

use maia_base::say;
use maia_base::work::Cancel;
use maia_ops::checksum::{self, Kind};
use maia_ui::{Button, IconButton, TextField, icons, line, mono, spinner, style, words};
use rune::{El, TextEdit, Tx};

use super::{Properties, SIDE};
use crate::app::App;
use crate::dialog::{News, edit_in};

/// What came of it: the digits, or why there are none.
type Found = Result<String, String>;

/// One being worked out. It stops when this goes.
struct Work {
    kind: Kind,
    answer: Receiver<Found>,
    cancel: Cancel,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// The field and what is known.
#[derive(Default)]
pub struct Sum {
    wanted: TextEdit,
    work: Option<Work>,
    found: Option<(Kind, Found)>,
}

impl Sum {
    /// Takes in what was worked out.
    pub fn poll(&mut self) -> bool {
        let Some(work) = &self.work else { return false };
        let Ok(found) = work.answer.try_recv() else {
            return false;
        };
        self.found = Some((work.kind, found));
        self.work = None;
        true
    }

    #[cfg(test)]
    pub fn is_busy(&self) -> bool {
        self.work.is_some()
    }

    /// Something was pasted: its length says of what kind it is.
    fn typed(&mut self, app: &App, path: &std::path::Path) {
        if let Some(kind) = Kind::of(&checksum::digits(&self.wanted.text)) {
            self.start(app, path, kind);
        }
    }

    fn start(&mut self, app: &App, path: &std::path::Path, kind: Kind) {
        let known = self.found.as_ref().is_some_and(|(known, _)| *known == kind);
        if known || self.work.as_ref().is_some_and(|work| work.kind == kind) {
            return;
        }
        let (cancel, tools) = (Cancel::new(), app.engines.around.tools.clone());
        let (path, stop) = (path.to_path_buf(), cancel.clone());
        let answer = app.engines.long_errand(move || {
            checksum::of_file(&path, kind, &tools, &stop).map_err(|error| say::error(&error))
        });
        self.found = None;
        self.work = Some(Work {
            kind,
            answer,
            cancel,
        });
    }

    /// The part of the dialog.
    pub fn view(&self, app: &App) -> El {
        let look = &app.look;
        let field = TextField::new(look, "properties/sum", &self.wanted, "Checksum")
            .hint("Paste one to compare")
            .mono()
            .el(
                |app: &mut App| edit_in(app, |it: &mut Properties| &mut it.sum.wanted),
                |app: &mut App, _: &mut Tx| in_sum(app, Self::typed),
                |_: &mut App, _: &mut Tx| {},
            );
        let work_out = (self.found.is_none() && self.work.is_none()).then(|| {
            Button::new(look, "properties/sha", "Work Out SHA-256")
                .on_press(|app: &mut App, _: &mut Tx| {
                    in_sum(app, |it, app, path| it.start(app, path, Kind::Sha256));
                })
                .el()
        });
        let row = rune::row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(line("Checksum", style::TEXT, look.colors.quiet).w(SIDE + 4.0))
            .child(rune::col().grow(1.0).shrink().min_w(0.0).child(field))
            .children(work_out);
        let below = rune::col()
            .w_full()
            .pl(SIDE + 12.0)
            .gap(4.0)
            .children(self.result(app));
        rune::col().w_full().gap(8.0).child(row).child(below)
    }

    fn result(&self, app: &App) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        if let Some(work) = &self.work {
            let words = format!("Working out {}", work.kind.label());
            let row = rune::row()
                .gap(8.0)
                .items_center()
                .child(spinner(look, 14.0, c.faint))
                .child(line(words, style::TEXT, c.quiet));
            return vec![row];
        }
        let wanted = checksum::digits(&self.wanted.text);
        let mut parts = Vec::new();
        match &self.found {
            Some((kind, Ok(digits))) => {
                if Kind::of(&wanted) == Some(*kind) {
                    parts.push(verdict(app, wanted == *digits));
                }
                let whole = digits.clone();
                let copy = IconButton::new(look, "properties/copy-sum", &icons::COPY, "Copy")
                    .size(24.0)
                    .on_press(move |app: &mut App, tx: &mut Tx| {
                        tx.copy(whole.clone());
                        app.notices.say("Copied the checksum");
                    })
                    .el();
                let row = rune::row()
                    .w_full()
                    .gap(8.0)
                    .items_start()
                    .child(
                        mono(look, digits.clone())
                            .wrap()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(copy);
                parts.extend([line(kind.label(), style::META, c.quiet), row]);
            }
            Some((_, Err(why))) => parts.push(words(why.clone(), style::TEXT, c.danger)),
            None => {}
        }
        if !wanted.is_empty() && Kind::of(&wanted).is_none() {
            let why = "That is no MD5, SHA-1, SHA-256 or SHA-512 checksum.";
            parts.push(words(why, style::META, c.quiet));
        }
        parts
    }
}

fn verdict(app: &App, fits: bool) -> El {
    let c = &app.look.colors;
    let (icon, ink, said) = if fits {
        (&icons::CIRCLE_CHECK, c.accent_text, "It is the same")
    } else {
        (
            &icons::TRIANGLE_ALERT,
            c.danger,
            "It is another: the file is not what it should be",
        )
    };
    rune::row()
        .gap(8.0)
        .items_center()
        .role("status")
        .child(rune::icon(icon, 16.0).color(ink))
        .child(words(said, style::LABEL, ink))
}

fn in_sum(app: &mut App, work: impl FnOnce(&mut Sum, &App, &std::path::Path)) {
    app.in_dialog(|it: &mut Properties, app| {
        if let [one] = it.paths.as_slice() {
            work(&mut it.sum, app, one);
        }
        News::Some
    });
}
