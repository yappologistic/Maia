//! Lines that the menus of git have in common.

use std::path::{Path, PathBuf};

use maia_config::Command;
use maia_ui::{Item, icons};
use rune::{Icon, Tx};

use crate::app::App;
use crate::palette::sign;
use crate::popup::Lines;

/// A line of a menu with a sign. `off` when there is nothing it could do now.
pub fn act(name: impl Into<String>, sign: &'static Icon, off: bool) -> Item {
    Item::act(name).signed(sign).off_when(off)
}

/// The same for what loses something.
pub fn danger(name: impl Into<String>, sign: &'static Icon, off: bool) -> Item {
    act(name, sign, off).dangerous()
}

/// The lines that lead to the file at `path`, which are off when it `is_gone`.
pub fn lead_to(lines: &mut Lines, path: &Path, is_gone: bool) {
    let (open, seen) = (path.to_owned(), path.to_owned());
    lines
        .line(
            act("Open", sign(Command::Activate), is_gone),
            move |app: &mut App, _: &mut Tx| app.open_files(vec![open.clone()]),
        )
        .line(
            act("Show in Folder", &icons::FOLDER_OPEN, is_gone),
            move |app: &mut App, _: &mut Tx| app.show_file(&seen),
        );
}

/// The lines for the history and the path of a file, which there are for one that is gone too.
pub fn tell_of(lines: &mut Lines, path: PathBuf) {
    let of = path.clone();
    lines
        .line(
            act("File History", &icons::HISTORY, false),
            move |app: &mut App, _: &mut Tx| app.show_file_history(&of),
        )
        .rule()
        .line(
            act("Copy Path", sign(Command::CopyPathRaw), false),
            move |app: &mut App, tx: &mut Tx| {
                app.copy_path(&path, false, tx);
            },
        );
}
