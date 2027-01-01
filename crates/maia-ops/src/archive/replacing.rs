//! Archives that are being replaced by changed copies of themselves. Where two files cannot change
//! places in one step, as on Windows, nothing has the name of the archive for a moment. Whoever looks
//! for it then is not to take it for gone.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use maia_base::work::lock;

use super::{Archives, is_archive};
use crate::place::folded_path;
use crate::trash::real;

/// Nobody waits longer for an archive that is being replaced. It takes as long as the trash takes to
/// get the old one.
const LONGEST: Duration = Duration::from_secs(5);

/// What is known of that. Clones of [`Archives`] share it.
#[derive(Debug, Default)]
pub(super) struct Replacing {
    state: Mutex<State>,
    over: Condvar,
}

#[derive(Debug, Default)]
struct State {
    /// The names of each that is being replaced now, as [`names`] has them.
    now: Vec<HashSet<PathBuf>>,
    /// How often that was over.
    done: u64,
}

/// An archive is being replaced for as long as this lives.
#[must_use]
#[derive(Debug)]
pub(crate) struct Replaced<'a> {
    all: &'a Replacing,
    names: HashSet<PathBuf>,
}

impl Drop for Replaced<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.all.state);
        if let Some(at) = state.now.iter().position(|it| *it == self.names) {
            state.now.swap_remove(at);
        }
        state.done += 1;
        self.all.over.notify_all();
    }
}

/// What those of `paths` that are archives may be called, links on the way followed and not, large
/// letters for small. Nobody loses anything by waiting for one that is another.
fn names<'a>(paths: impl IntoIterator<Item = &'a Path>) -> HashSet<PathBuf> {
    let archives = paths.into_iter().filter(|path| is_archive(path));
    archives
        .flat_map(|path| [folded_path(path), folded_path(&real(path))])
        .collect()
}

impl Archives {
    /// Says that the archive at each of `paths` is being replaced for as long as the answer lives: it
    /// is one, by its own name and by that of a link to it. What is no archive needs no such word.
    pub(crate) fn replacing(&self, paths: &[&Path]) -> Option<Replaced<'_>> {
        let names = Some(names(paths.iter().copied())).filter(|names| !names.is_empty())?;
        lock(&self.replacing.state).now.push(names.clone());
        Some(Replaced {
            all: &self.replacing,
            names,
        })
    }

    /// What `look` finds at `path`, which is in an archive or is one. An `Err` is an answer too, which
    /// it is not sure of: it looks again when a job has replaced the archive meanwhile, once that is
    /// over. For a thread that may wait.
    pub fn look<T>(&self, path: &Path, mut look: impl FnMut() -> Result<T, T>) -> T {
        loop {
            let before = lock(&self.replacing.state).done;
            match look() {
                Ok(sure) => return sure,
                Err(_) if self.was_replaced(path, before) => {}
                Err(unsure) => return unsure,
            }
        }
    }

    /// Whether an archive was replaced since `before` of them were. Waits for the one that `path`
    /// is in.
    fn was_replaced(&self, path: &Path, before: u64) -> bool {
        let names = names(path.ancestors());
        let is_replaced = |state: &mut State| state.now.iter().any(|it| !it.is_disjoint(&names));
        let state = lock(&self.replacing.state);
        let over = &self.replacing.over;
        let waited = over.wait_timeout_while(state, LONGEST, is_replaced);
        let (state, waited) = waited.unwrap_or_else(PoisonError::into_inner);
        !waited.timed_out() && state.done != before
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use maia_base::tool::Tools;

    use super::*;

    /// It is looked for in the very moment in which nothing has its name.
    #[test]
    fn an_archive_that_is_being_replaced_is_waited_for() {
        let folder = maia_testkit::TempFolder::new();
        let archive = folder.path().join("a.zip");
        std::fs::write(&archive, "new").unwrap();
        let (archives, part) = (Archives::new(Tools::system()), folder.path().join("part"));
        let clone = archives.clone();
        let (found_none, goes_on) = channel();
        std::thread::scope(|scope| {
            let replaced = clone.replacing(&[&archive]);
            std::fs::rename(&archive, &part).unwrap();
            let (part, archive) = (&part, &archive);
            scope.spawn(move || {
                goes_on.recv().unwrap();
                std::fs::rename(part, archive).unwrap();
                drop(replaced);
            });
            let looked = archives.look(&archive.join("in"), || {
                let found = std::fs::read_to_string(archive).ok();
                let _ = found_none.send(());
                if found.is_some() {
                    Ok(found)
                } else {
                    Err(found)
                }
            });
            assert_eq!(looked.as_deref(), Some("new"));
        });
    }

    /// A tab has the name that the person came by, and the job that of the disk.
    #[test]
    fn it_is_the_same_by_another_spelling_and_by_a_link() {
        let (asked, own) = (Path::new("/there/link.zip"), Path::new("/there/pack.zip"));
        let replaced = names([asked, own]);
        let is_it = |at: &str| !replaced.is_disjoint(&names(Path::new(at).ancestors()));
        for at in [
            "/there/link.zip/in",
            "/there/PACK.ZIP/in",
            "/There/pack.zip",
        ] {
            assert!(is_it(at), "{at}");
        }
        for at in ["/there", "/there/other.zip/in", "/there/pack.txt"] {
            assert!(!is_it(at), "{at}");
        }
    }

    #[test]
    fn nobody_waits_for_what_is_gone_or_for_another_archive() {
        let archives = Archives::new(Tools::system());
        let _other = archives.replacing(&[Path::new("/there/b.zip")]);
        assert!(archives.replacing(&[Path::new("/there/b.txt")]).is_none());
        let mut looks = 0;
        let begun = std::time::Instant::now();
        let found = archives.look(Path::new("/there/a.zip/in"), || {
            looks += 1;
            Err("nothing")
        });
        assert_eq!((found, looks), ("nothing", 1));
        assert!(begun.elapsed() < LONGEST);
    }
}
