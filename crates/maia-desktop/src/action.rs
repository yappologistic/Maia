//! Commands of the person's own for the menu.
//!
//! A command has `%f`, `%F`, `%d` and `%n` where paths and names go. Those never become part of
//! what is run, so nothing in a name is, whatever quotes the person put around the places.

use std::path::{Path, PathBuf};

use crate::mime::Launcher;
use crate::sys;

/// Whether an action for `extensions` (with commas between them; none for any) is offered for
/// a file with `extension`, given without its dot and in lower case.
pub fn is_for(extensions: &str, extension: &str) -> bool {
    let mut wanted = extensions
        .split(',')
        .map(|one| one.trim().trim_start_matches('.'))
        .filter(|one| !one.is_empty())
        .peekable();
    wanted.peek().is_none() || wanted.any(|one| one.eq_ignore_ascii_case(extension))
}

/// Runs `command` in `folder` for `files` and lets it go. `%f` is the first path, `%F` every
/// path, `%d` the folder and `%n` every name; `%%f` is a plain `%f`.
pub fn run(
    launcher: &Launcher,
    command: &str,
    in_terminal: bool,
    folder: &Path,
    files: &[PathBuf],
) -> Result<(), String> {
    let command = sys::action::filled(command, folder, files)?;
    if in_terminal {
        launcher.run_in_terminal(folder, &command)
    } else {
        launcher.run_command(folder, &command)
    }
}

/// The words of a command, with quotes around those that hold blanks.
pub(crate) fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            None if matches!(c, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use maia_base::tool::Tools;

    use super::*;
    use crate::mime::Catalogue;
    use crate::place::{Folders, Session};
    use crate::testing::{calls, folder, stand_in, until};

    #[test]
    fn actions_are_offered_by_extension() {
        assert!(is_for("", "txt") && is_for(" , ", ""));
        assert!(is_for("sh, .PY ,AppImage", "py") && is_for("AppImage", "appimage"));
        assert!(!is_for("sh,py", "txt") && !is_for("sh", ""));
    }

    #[test]
    fn a_command_is_started_with_the_files() {
        let at = folder("action-run");
        let tools = Tools::system();
        let (folders, session) = (Folders::below(&at), Session::bare());
        let catalogue = Catalogue::new(folders.clone(), session.clone(), tools.clone());
        let launcher = Launcher::new(Arc::new(catalogue), folders, session, tools);
        stand_in(&at, "show", "");
        let show = Tools::stand_ins(&at).find("show").unwrap();
        let file = at.join("a b.txt");
        let command = format!("\"{}\" --name %n %f", show.display());
        run(&launcher, &command, false, &at, std::slice::from_ref(&file)).unwrap();
        let mut called = Vec::new();
        until("it is started", || {
            called.extend(calls(&at));
            !called.is_empty()
        });
        assert_eq!(called, [format!("show --name a b.txt {}", file.display())]);
    }
}
