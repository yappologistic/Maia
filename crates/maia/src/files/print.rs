//! Printing: which printer, and how many copies.

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_base::can;
use maia_desktop::send::print::{self, Printers};
use maia_ui::{Button, Dialog as Sheet, Kind, Look, dot, icons, line, spinner, style, words};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx};

use super::common::{labelled, name, stepper, what};
use crate::app::App;
use crate::dialog::{Dialog, News};

/// CUPS takes no more.
const MOST_COPIES: u32 = 99;
const SIDE: f32 = 56.0;

struct Print {
    files: Vec<PathBuf>,
    /// The printers there are; nothing until they are known.
    printers: Option<Printers>,
    asking: Option<Receiver<Printers>>,
    /// The place of the one that is chosen.
    at: usize,
    copies: u32,
}

impl Print {
    fn names(&self) -> &[String] {
        self.printers.as_ref().map_or(&[], |it| &it.names)
    }

    fn printer(&self, app: &App, at: usize, name: &str) -> El {
        let look = &app.look;
        let c = &look.colors;
        let on = at == self.at;
        let usual = self.printers.as_ref().and_then(|it| it.default) == Some(at);
        let row = rune::row()
            .key(format!("print/to/{at}"))
            .w_full()
            .h(style::HIGH)
            .px(8.0)
            .gap(10.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("radio")
            .label(if usual {
                format!("{name}, Usual")
            } else {
                name.to_owned()
            })
            .checked(on)
            .focus_selected(on)
            .child(ring(look, on))
            .child(line(name, style::TEXT, c.ink).grow(1.0).min_w(0.0))
            .children(usual.then(|| line("Usual", style::META, c.quiet)));
        look.answers(row, None)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                if let Some(it) = app.dialog_as::<Self>() {
                    it.at = at;
                }
                if tx.press_clicks() == 2 {
                    app.print_now();
                }
            })
    }
}

/// The mark of the one of several that is taken.
fn ring(look: &Look, on: bool) -> El {
    let c = &look.colors;
    rune::row()
        .size(16.0, 16.0)
        .center()
        .radius(8.0)
        .fill(if on { c.accent } else { c.sheet })
        .border(1.0, if on { c.accent } else { c.faint })
        .children(on.then(|| dot(c.on_accent, 6.0)))
}

impl Dialog for Print {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let names = self.names();
        let printers = match &self.printers {
            None => rune::row()
                .h(style::HIGH)
                .gap(8.0)
                .items_center()
                .child(spinner(look, 14.0, c.faint))
                .child(line("Looking for printers", style::TEXT, c.quiet)),
            Some(_) if names.is_empty() => words(
                "No printer is set up on this computer.",
                style::TEXT,
                c.quiet,
            ),
            Some(_) => {
                let rows = names.iter().enumerate();
                let rows = rows.map(|(at, name)| self.printer(app, at, name));
                rune::col()
                    .key("print/printers")
                    .w_full()
                    .max_h(240.0)
                    .scroll(ScrollSpec::default())
                    .role("radiogroup")
                    .label("Printer")
                    .focus_group()
                    .children(rows)
            }
        };
        let copies = stepper(
            look,
            "print/copies",
            "copies",
            self.copies,
            1..=MOST_COPIES,
            |app, copies| {
                if let Some(it) = app.dialog_as::<Self>() {
                    it.copies = copies;
                }
            },
        );
        // Elsewhere the program that prints asks for them.
        let asks = can::PRINTERS && !names.is_empty();
        let copies = labelled(look, "Copies", SIDE, rune::row().child(copies));
        Sheet::new(look, "print", format!("Print {}", what(&self.files)))
            .icon(&icons::PRINTER)
            .width(400.0)
            .body(std::iter::once(printers).chain(asks.then_some(copies)))
            .foot([
                Button::new(look, "print/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "print/yes", "Print")
                    .kind(Kind::Main)
                    .off(names.is_empty())
                    .on_press(|app: &mut App, _: &mut Tx| app.print_now())
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    /// The arrows choose: up and down the printer, left and right the copies.
    fn key(&mut self, app: &mut App, event: &KeyEvent, _: &mut Tx) -> News {
        if event.mods != rune::Mods::default() {
            return News::None;
        }
        let last = self.names().len().saturating_sub(1);
        match &event.key {
            Key::Up => self.at = self.at.saturating_sub(1),
            Key::Down => self.at = (self.at + 1).min(last),
            Key::Left | Key::Right if !can::PRINTERS => return News::None,
            Key::Left => self.copies = self.copies.saturating_sub(1).max(1),
            Key::Right => self.copies = (self.copies + 1).min(MOST_COPIES),
            Key::Enter if !self.names().is_empty() => {
                self.send(app);
                return News::Close;
            }
            _ => return News::None,
        }
        News::Some
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        let Some(found) = self.asking.as_ref().and_then(|it| it.try_recv().ok()) else {
            return News::None;
        };
        self.at = found.default.unwrap_or(0);
        (self.printers, self.asking) = (Some(found), None);
        News::Some
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.asking.is_some()
    }
}

impl Print {
    fn send(&self, app: &mut App) {
        let Some(printer) = self.names().get(self.at).cloned() else {
            return;
        };
        let (files, copies) = (self.files.clone(), self.copies);
        let tools = app.engines.around.tools.clone();
        app.later(
            move || print::send(&tools, &printer, copies, &files),
            |app, sent, _| match sent {
                Ok(said) => app.notices.say(said),
                Err(why) => app.notices.complain(why),
            },
        );
    }
}

impl App {
    /// Asks which printer the files that are chosen go to.
    pub(super) fn print(&mut self) {
        let Some(files) = self.files_on_disk("Choose files to print first") else {
            return;
        };
        let tools = self.engines.around.tools.clone();
        if !print::is_possible(&tools) {
            return self.notices.complain("Printing needs CUPS");
        }
        let types = self.engines.catalogue.types();
        let cannot = files.iter().map(|file| name(file));
        let mut cannot = cannot.filter(|name| !print::is_printable(&types, name));
        if let Some(first) = cannot.next() {
            let why = format!("{first} cannot be printed as it is. Print it from its program");
            return self.notices.complain(why);
        }
        self.show_print(files, None);
    }

    /// Opens the dialog, with `printers` when they are known.
    pub(super) fn show_print(&mut self, files: Vec<PathBuf>, printers: Option<Printers>) {
        let tools = self.engines.around.tools.clone();
        let asking = printers
            .is_none()
            .then(|| self.engines.long_errand(move || print::printers(&tools)));
        self.show(Print {
            files,
            at: printers.as_ref().and_then(|it| it.default).unwrap_or(0),
            printers,
            asking,
            copies: 1,
        });
    }

    fn print_now(&mut self) {
        let Some(open) = self.over.dialog.take() else {
            return;
        };
        let open: Box<dyn std::any::Any> = open;
        if let Ok(open) = open.downcast::<Print>() {
            open.send(self);
        }
    }
}
