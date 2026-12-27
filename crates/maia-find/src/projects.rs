//! The git repositories in the home folder, the ones visited last first, and what in each is only
//! on this computer.
//!
//! What was found is kept in a file, so that the list is there at once the next time and brought
//! up to date while it shows. Branches are read from the files of the repository. What is
//! unsaved is asked of git, for the rows on screen or, while only the unsaved are shown, for all.

mod find;
mod unsaved;

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use maia_base::Wake;
use maia_base::paths::{short_at, typed};
use maia_base::work::{Cancel, CancelOnDrop, Pool, start};
use maia_fs::fuzzy::{Scratch, Words};

use crate::project::Git;
pub use find::{Project, find, rank, read};
pub use unsaved::{Unsaved, unsaved};

/// Repositories asked about at once.
const ASKS: usize = 3;

/// Where projects are looked for.
#[derive(Clone, Debug)]
pub struct Place {
    /// The home folder.
    pub home: PathBuf,
    /// The file that keeps what was found.
    pub cache: PathBuf,
    /// The folders visited last, the last one first.
    pub recent: Vec<PathBuf>,
}

/// What git said about a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// It has not answered yet.
    Asking,
    /// This is in it.
    Said(Unsaved),
    /// It couldn't say.
    Unknown,
}

enum News {
    /// The projects in their order, and whether these are all.
    List(Vec<Project>, bool),
    Said(PathBuf, Option<Unsaved>),
}

/// The list of projects. Dropping it stops its work.
pub struct Projects {
    home: PathBuf,
    items: Vec<Project>,
    done: bool,
    query: String,
    only_unsaved: bool,
    shown: Vec<usize>,
    /// Rows on screen.
    seen: Range<usize>,
    said: HashMap<PathBuf, Asked>,
    asking: usize,
    git: Option<Git>,
    pool: Pool,
    tell: Sender<News>,
    news: Receiver<News>,
    wake: Wake,
    stop: CancelOnDrop,
}

/// The projects that were found the last time, as kept in `cache`. Some may be gone.
pub fn known(cache: &Path) -> Vec<PathBuf> {
    find::kept(cache)
}

impl Projects {
    /// Starts looking. Without `git` nothing is known of unsaved work.
    pub fn start(place: Place, git: Option<Git>, wake: Wake) -> Self {
        let (tell, news) = channel();
        let cancel = Cancel::new();
        let (theirs, until, woken) = (tell.clone(), cancel.clone(), wake.clone());
        let home = place.home.clone();
        start("projects", move || look(&place, &theirs, &until, &woken));
        Self {
            home,
            items: Vec::new(),
            done: false,
            query: String::new(),
            only_unsaved: false,
            shown: Vec::new(),
            seen: 0..0,
            said: HashMap::new(),
            asking: 0,
            git,
            pool: Pool::new("project status", ASKS),
            tell,
            news,
            wake,
            stop: CancelOnDrop(cancel),
        }
    }

    /// Takes in what is new. True when what is shown may have changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(piece) = self.news.try_recv() {
            changed = true;
            match piece {
                News::List(items, done) => {
                    self.items = items;
                    self.done = done;
                }
                News::Said(root, unsaved) => {
                    self.asking = self.asking.saturating_sub(1);
                    self.said
                        .insert(root, unsaved.map_or(Asked::Unknown, Asked::Said));
                }
            }
        }
        if changed {
            self.sift();
        }
        self.ask_on();
        changed
    }

    /// Shows the projects that `query` fits, best first.
    pub fn ask(&mut self, query: &str) {
        query.clone_into(&mut self.query);
        self.sift();
    }

    /// Shows only what has work that is nowhere else, or everything again.
    pub fn only_unsaved(&mut self, only: bool) {
        self.only_unsaved = only;
        self.sift();
        self.ask_on();
    }

    /// Tells which rows are on screen: git is asked about those.
    pub fn on_screen(&mut self, rows: Range<usize>) {
        self.seen = rows;
        self.ask_on();
    }

    /// How many projects are shown.
    pub fn count(&self) -> usize {
        self.shown.len()
    }

    /// The project in a row, the best first.
    pub fn row(&self, row: usize) -> Option<&Project> {
        self.items.get(*self.shown.get(row)?)
    }

    /// What git said about a project; `None` when it was not asked.
    pub fn said(&self, project: &Project) -> Option<Asked> {
        self.said.get(&project.root).copied()
    }

    /// Whether every project was found.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// How many projects are still to be asked about while only the unsaved are shown.
    pub fn checking(&self) -> usize {
        let open = |project: &&Project| matches!(self.said(project), None | Some(Asked::Asking));
        if self.only_unsaved && self.git.is_some() {
            self.items.iter().filter(open).count()
        } else {
            0
        }
    }

    /// Whether more may come to be shown.
    pub fn is_looking(&self) -> bool {
        !self.done || self.checking() > 0
    }

    /// What is said where the rows would be, when there are none.
    pub fn empty_note(&self) -> &'static str {
        let answered = |project: &Project| matches!(self.said(project), Some(Asked::Said(_)));
        match (self.items.is_empty(), self.done) {
            (true, false) => "Looking for git repositories in your home folder…",
            (true, true) => "No git repositories in your home folder",
            (_, false) if self.is_sifted_by_name() => "No project by that name so far",
            _ if self.is_sifted_by_name() => "No project by that name",
            _ if self.is_looking() => "Nothing unsaved so far",
            _ if !self.items.iter().all(answered) => {
                "Nothing unsaved is known of, but git could not say of every project"
            }
            _ => "Nothing unsaved: every project is committed, pushed and without stashes",
        }
    }

    fn is_sifted_by_name(&self) -> bool {
        !self.only_unsaved || !self.query.is_empty()
    }

    fn sift(&mut self) {
        let kept = |project: &Project| {
            !self.only_unsaved
                || matches!(self.said.get(&project.root), Some(Asked::Said(said)) if said.any())
        };
        let words = Words::new(&typed(&self.query));
        let mut scratch = Scratch::default();
        let mut hits: Vec<(i32, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, project)| kept(project))
            .filter_map(|(at, project)| {
                let path = short_at(&project.root, &self.home);
                Some((words.score(&project.name, &path, &mut scratch)?, at))
            })
            .collect();
        hits.sort_by_key(|&(score, at)| (std::cmp::Reverse(score), at));
        self.shown = hits.into_iter().map(|(_, at)| at).collect();
    }

    /// Asks about the next few that matter now and were not asked about.
    fn ask_on(&mut self) {
        let Some(git) = &self.git else {
            return;
        };
        let seen = self.seen.clone();
        let seen = self.shown.get(seen.start..seen.end.min(self.shown.len()));
        let all = if self.only_unsaved {
            0..self.items.len()
        } else {
            0..0
        };
        let wanted = seen.unwrap_or_default().iter().copied().chain(all);
        for project in wanted.filter_map(|at| self.items.get(at)) {
            if self.asking >= ASKS {
                return;
            }
            let root = project.root.clone();
            if self.said.contains_key(&root) {
                continue;
            }
            self.said.insert(root.clone(), Asked::Asking);
            self.asking += 1;
            let (git, cancel) = (Git::clone(git), self.stop.0.clone());
            let (tell, wake) = (self.tell.clone(), self.wake.clone());
            self.pool.run(move || {
                let said = unsaved(&root, &git, &cancel);
                if tell.send(News::Said(root, said)).is_ok() {
                    wake.wake();
                }
            });
        }
    }
}

fn look(place: &Place, tell: &Sender<News>, cancel: &Cancel, wake: &Wake) {
    let known = find::kept(&place.cache);
    let ranked = |roots: Vec<PathBuf>| {
        let projects = roots.iter().filter_map(|root| read(root)).collect();
        rank(projects, &place.recent)
    };
    let known = ranked(known);
    if !known.is_empty() && tell.send(News::List(known, false)).is_ok() {
        wake.wake();
    }
    let found = ranked(find(&place.home, cancel));
    if cancel.is_cancelled() {
        return;
    }
    // Losing the file costs a wait the next time, no more.
    let _ = find::keep(&place.cache, &found);
    if tell.send(News::List(found, true)).is_ok() {
        wake.wake();
    }
}

#[cfg(test)]
mod tests;
