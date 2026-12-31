//! Pasting into the terminal, and the question before several lines are.

use maia_base::say;
use maia_ui::{Button, Dialog as Sheet, Kind, icons, mono};
use rune::{Cx, El, Tx};

use crate::app::App;
use crate::dialog::Dialog;

/// Lines that are shown of what waits to be pasted.
const SHOWN: usize = 12;

/// Types the text that was copied.
pub(super) fn paste(tx: &mut Tx) {
    tx.read_clipboard(|app: &mut App, held: &rune::ClipboardContent, tx| {
        app.type_pasted(held.text(), tx);
    });
}

impl App {
    /// Some shells do not tell what is pasted from what is typed and run each line of it. One line
    /// waits there for Enter, as it does in the others, and more are asked about: whatever runs in
    /// the terminal, as it cannot be known for certain that it is no shell.
    pub(super) fn type_pasted(&mut self, text: &str, tx: &mut Tx) {
        let shell = self.terminal.shells.front();
        match shell.map_or(0, |shell| shell.lines_taken(text)) {
            0 => self.type_lines(text, tx),
            1 => self.type_lines(text.trim_end_matches(['\r', '\n']), tx),
            count => self.show(Lines {
                text: text.to_owned(),
                count,
            }),
        }
    }

    fn type_lines(&mut self, text: &str, tx: &mut Tx) {
        if text.is_empty() {
            return;
        }
        let Some(shell) = self.terminal.shells.shown() else {
            return;
        };
        if !shell.paste(text) {
            self.notices
                .complain("The program in the terminal takes no more text just now");
        }
        self.terminal.stir(tx.clock());
    }
}

/// The question whether to paste several lines.
struct Lines {
    text: String,
    count: usize,
}

impl Dialog for Lines {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let lines = say::count(self.count, "line", "lines");
        // A command further down shows itself all the same.
        let full = self
            .text
            .split(['\n', '\r'])
            .filter(|line| !line.trim().is_empty());
        let mut shown: Vec<&str> = full.take(SHOWN).collect();
        if self.count > SHOWN {
            shown.push("\u{2026}");
        }
        Sheet::new(look, "paste", format!("Paste {lines}?"))
            .icon(&icons::TERMINAL)
            .about("Each is taken as if you had typed it and pressed Enter, so a shell runs it at once.")
            .width(520.0)
            .alert()
            .body([mono(look, shown.join("\n")).wrap_anywhere()])
            .foot([
                Button::new(look, "paste/no", "Cancel")
                    .on_press(|app: &mut App, tx: &mut Tx| {
                        app.close_dialog();
                        app.type_in_terminal(tx);
                    })
                    .el()
                    // Enter is what follows a paste by habit, and what has run has run.
                    .autofocus(),
                Button::new(look, "paste/yes", "Paste")
                    .kind(Kind::Main)
                    .on_press(|app: &mut App, tx: &mut Tx| {
                        let text = app.dialog_as::<Self>().map(|it| it.text.clone());
                        app.close_dialog();
                        app.type_lines(&text.unwrap_or_default(), tx);
                        app.type_in_terminal(tx);
                    })
                    .el(),
            ])
            .el(|app: &mut App, tx: &mut Tx| {
                app.close_dialog();
                app.type_in_terminal(tx);
            })
    }
}
