//! Layouts: panels with their tabs, kept under a name to be laid out again.

use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::ask::{Ask, Name};
use crate::keep::Placed;
use maia_ui::icons;

/// Layouts kept. More cannot be told apart in a list.
const MOST: usize = 100;

impl App {
    pub(super) fn run_layouts(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::SaveLayout => {
                Name::new("Save this layout", "", "Save", |app, name, _| {
                    app.save_layout(name)
                })
                .about("Panels, tabs and how each folder is shown come back together.")
                .open(self, tx);
            }
            _ => return false,
        }
        true
    }

    fn save_layout(&mut self, name: &str) -> Result<(), String> {
        if self.saved.layouts.contains_key(name) {
            let own = name.to_owned();
            let title = format!("Replace the layout “{name}”?");
            let about = "There is one with that name already.";
            self.show(Ask::new(&icons::LAYOUT_GRID, title, about).answer(
                "Replace",
                move |app, _| {
                    app.keep_layout(own.clone());
                },
            ));
            return Ok(());
        }
        if self.saved.layouts.len() >= MOST {
            return Err("Delete a layout first: there are a hundred".into());
        }
        self.keep_layout(name.to_owned());
        Ok(())
    }

    /// Keeps the panels as they are under `name`.
    pub fn keep_layout(&mut self, name: String) {
        let Some(mut layout) = self.layout() else {
            return;
        };
        self.placed.note_size(&mut layout);
        self.notices.say(format!("Saved the layout “{name}”"));
        self.saved.layouts.insert(name, layout);
        self.keep_saved();
    }

    /// Lays out the panels as they are kept under `name`, in a window as large as it was then.
    pub fn wear_saved(&mut self, name: &str, tx: &mut Tx) {
        let Some(layout) = self.saved.layouts.get(name).cloned() else {
            return;
        };
        if !self.wear_layout(&layout) {
            self.notices
                .complain(format!("The layout “{name}” cannot be read"));
            return;
        }
        let (turns, size) = Placed::of_layout(&layout).asks(tx.window_maximized());
        if turns {
            tx.toggle_maximized();
        }
        if let Some(size) = size {
            tx.resize_window(size);
        }
    }

    /// Forgets the layout `name` once that is sure.
    pub fn ask_forget_layout(&mut self, name: String) {
        let title = format!("Delete the layout “{name}”?");
        let about = "Folders and files stay as they are.";
        self.show_over(Ask::new(&icons::TRASH_2, title, about).danger().answer(
            "Delete",
            move |app, _| {
                app.saved.layouts.remove(&name);
                app.keep_saved();
                app.look_at_layouts();
                app.notices.say(format!("Deleted the layout “{name}”"));
            },
        ));
    }
}
