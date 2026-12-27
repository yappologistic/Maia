//! Texts that are not saved when Maia has to end and nobody can be asked: the computer is shut
//! down, or the session ends. They are kept, and shown at the next start.

use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use maia_base::files::{free_name, private, private_folder};
use maia_base::{names, say};
use maia_ui::icons;

use crate::app::App;
use crate::ask::Ask;

/// A text that this window kept.
pub(in crate::inspect) struct Draft {
    /// Its own file.
    at: PathBuf,
    /// The name of the file it is meant for, and what that is to have.
    text: (OsString, Vec<u8>),
}

impl App {
    /// Where such texts are, each under the name of its file, for its owner alone.
    fn drafts(&self) -> PathBuf {
        self.engines.around.state.join("unsaved")
    }

    /// Keeps the texts that are not in their files yet. Others that this window kept before go: it
    /// went on after all, or what was being written is written. The new ones are there first, for
    /// the computer may be off at any moment.
    pub(crate) fn keep_drafts(&mut self) {
        let folder = self.drafts();
        let mut old = std::mem::take(&mut self.inspect.drafts);
        let texts = self.edits().filter_map(|(_, editing)| editing.draft());
        let (mut kept, mut is_full) = (Vec::new(), false);
        for (name, bytes) in texts {
            let text = (name.to_owned(), bytes);
            if let Some(same) = old.iter().position(|old| old.text == text) {
                kept.push(old.swap_remove(same));
                continue;
            }
            match keep(&folder, name, &text.1) {
                Ok(at) => kept.push(Draft { at, text }),
                Err(_) => is_full = true,
            }
        }
        if is_full {
            // An older text is better than none.
            kept.append(&mut old);
        }
        for draft in old {
            let _ = std::fs::remove_file(draft.at);
        }
        self.inspect.drafts = kept;
    }

    /// Says that there are such texts, until nothing is in their folder any more.
    pub(crate) fn tell_of_drafts(&mut self) {
        let folder = self.drafts();
        let look = move || -> Vec<PathBuf> {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            entries.map(|entry| entry.path()).collect()
        };
        self.later(look, |app, drafts, _| {
            let Some(first) = drafts.first().cloned() else {
                return;
            };
            let title = match drafts.as_slice() {
                [one] => format!("“{}” was not saved", name_of(one)),
                many => format!("{} were not saved", say::count(many.len(), "text", "texts")),
            };
            let about = "Maia had to end before that. What was typed is kept in a folder of its \
                         own until you delete it there.";
            app.show_over(
                Ask::new(&icons::PENCIL, title, about)
                    .about(drafts)
                    .answer("Show", move |app, _| app.show_file(&first)),
            );
        });
    }
}

fn name_of(path: &Path) -> String {
    names::shown(path.file_name().unwrap_or_default())
}

/// Writes a text to a new file: another window may end at the same time, and keep one of the same
/// name.
fn keep(folder: &Path, name: &OsStr, bytes: &[u8]) -> io::Result<PathBuf> {
    private_folder(folder)?;
    loop {
        let at = free_name(folder, name);
        let mut options = OpenOptions::new();
        match private(options.write(true).create_new(true)).open(&at) {
            Ok(mut file) => {
                let written = file.write_all(bytes).and_then(|()| file.sync_all());
                if written.is_err() {
                    drop(file);
                    let _ = std::fs::remove_file(&at);
                }
                return written.map(|()| at);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}
