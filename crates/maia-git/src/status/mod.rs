//! What git says about the files of a work tree: a mark for every file that changed, for every
//! folder with changes below it, and what is ignored.

mod service;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use memchr::memchr;

pub use service::Statuses;

use crate::act::{Doing, doing};
use crate::git::{Git, settled};
use crate::guard::submodules;
use crate::paths::{bytes_to_git, from_git, to_git};
use crate::repository::Repository;

/// The largest answer that is read. A work tree with more changes than fit in this has no marks.
const MOST_OUTPUT: usize = 256 << 20;

/// What happened to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// It differs from what is staged.
    Modified,
    /// It is staged as it is, new or changed.
    Staged,
    /// git doesn't know it.
    Untracked,
    /// It is gone from the files or from the index.
    Deleted,
    /// It is staged under a new name.
    Renamed,
    /// A merge left both sides in it.
    Conflict,
    /// A folder with changes somewhere below it.
    Inside,
}

/// Whether to ask for ignored files too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ignored {
    /// They are asked for, and [`Status::is_ignored`] knows them.
    #[default]
    Listed,
    /// They are not.
    LeftOut,
}

/// How much changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// The paths that changed.
    pub paths: usize,
    /// Those with something staged.
    pub staged: usize,
    /// Those with something that is not. A path can be in both.
    pub unstaged: usize,
}

/// Where a path is in the text of the answer.
#[derive(Clone, Copy, Debug)]
struct Entry {
    from: u32,
    to: u32,
    mark: Mark,
}

/// The status of a whole work tree as git last gave it. Its paths stay in git's own answer, and
/// looking one up is a binary search, so a hundred thousand changes cost little more than their
/// names.
#[derive(Debug)]
pub struct Status {
    repository: Repository,
    text: Vec<u8>,
    /// Sorted by path.
    changed: Vec<Entry>,
    /// Sorted by path; a folder that is ignored as a whole is one entry.
    ignored: Vec<Entry>,
    counts: Counts,
    branch: String,
    ahead: u32,
    behind: u32,
    stopped: Option<Doing>,
}

/// Reads the status of a work tree. Blocks for as long as git takes: for a worker.
pub fn read(repository: &Repository, ignored: Ignored) -> io::Result<Status> {
    let git = Git::open(repository)?;
    let listed = match ignored {
        // Much faster than "traditional", which looks into every ignored folder.
        Ignored::Listed => "--ignored=matching",
        Ignored::LeftOut => "--ignored=no",
    };
    let tool = git.read()?.most_output(MOST_OUTPUT).args([
        "status",
        "--porcelain=v1",
        "-z",
        "--branch",
        "--untracked-files=normal",
        "--ignore-submodules=dirty",
        listed,
    ]);
    let mut status = Status::parse(repository.clone(), settled(tool.run()?)?);
    status.stopped = doing(repository);
    if repository.root().join(".gitmodules").exists() {
        status.look_into_submodules()?;
    }
    Ok(status)
}

impl Status {
    /// `git status --porcelain=v1 -z --branch`.
    fn parse(repository: Repository, text: Vec<u8>) -> Self {
        let mut status = Self {
            repository,
            text,
            changed: Vec::new(),
            ignored: Vec::new(),
            counts: Counts::default(),
            branch: String::new(),
            ahead: 0,
            behind: 0,
            stopped: None,
        };
        let text = std::mem::take(&mut status.text);
        let mut at = 0;
        while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
            let end = memchr(0, rest).unwrap_or(rest.len());
            let record = rest.get(..end).unwrap_or_default();
            let start = at;
            at += end + 1;
            if let Some(branch) = record.strip_prefix(b"## ") {
                status.read_branch(&String::from_utf8_lossy(branch));
                continue;
            }
            let [x, y, b' ', path @ ..] = record else {
                continue;
            };
            if matches!(x, b'R' | b'C') {
                // The name it had follows.
                let skipped = text.get(at..).unwrap_or_default();
                at += memchr(0, skipped).unwrap_or(skipped.len()) + 1;
            }
            let path = path.strip_suffix(b"/").unwrap_or(path);
            // git's answer is bounded well below this.
            let Ok(from) = u32::try_from(start + 3) else {
                break;
            };
            let entry = |mark| Entry {
                from,
                to: from + path.len() as u32,
                mark,
            };
            if *x == b'!' {
                status.ignored.push(entry(Mark::Inside));
                continue;
            }
            let mark = mark_of(*x, *y);
            let is_staged = !matches!(x, b' ' | b'?') && mark != Mark::Conflict;
            status.counts.paths += 1;
            status.counts.staged += usize::from(is_staged);
            status.counts.unstaged += usize::from(*y != b' ');
            status.changed.push(entry(mark));
        }
        for list in [&mut status.changed, &mut status.ignored] {
            list.sort_unstable_by(|a, b| path_of(&text, *a).cmp(path_of(&text, *b)));
        }
        status.text = text;
        status
    }

    /// "main...origin/main [ahead 3, behind 1]"
    fn read_branch(&mut self, said: &str) {
        let said = said.strip_prefix("No commits yet on ").unwrap_or(said);
        let name = said.split("...").next().unwrap_or_default();
        let name = name.split(' ').next().unwrap_or_default();
        name.clone_into(&mut self.branch);
        let counts = said
            .rsplit_once(" [")
            .and_then(|(_, c)| c.strip_suffix(']'));
        for part in counts.unwrap_or_default().split(", ") {
            match part.split_once(' ') {
                Some(("ahead", n)) => self.ahead = n.parse().unwrap_or(0),
                Some(("behind", n)) => self.behind = n.parse().unwrap_or(0),
                _ => {}
            }
        }
    }

    /// git was told not to look into submodules, because it would go by their settings
    /// unguarded. Each is asked on its own instead.
    fn look_into_submodules(&mut self) -> io::Result<()> {
        for (path, inner) in submodules(&self.repository)? {
            let path = &*to_git(&path);
            if self.mark_at(path).is_some() {
                continue;
            }
            // One that can't be read says nothing about the others.
            let Ok(git) = Git::open(&inner) else { continue };
            let changes = git.read()?.args([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=normal",
                "--ignore-submodules=dirty",
            ]);
            if changes.run().is_ok_and(|a| a.ok() && !a.out.is_empty())
                && let Ok(from) = u32::try_from(self.text.len())
            {
                self.text.extend_from_slice(path);
                let entry = Entry {
                    from,
                    to: from + path.len() as u32,
                    mark: Mark::Inside,
                };
                let place = self
                    .changed
                    .partition_point(|&e| path_of(&self.text, e) < path);
                self.changed.insert(place, entry);
            }
        }
        Ok(())
    }

    /// The top of the work tree, as the path it was asked through reaches it.
    pub fn root(&self) -> &Path {
        self.repository.root()
    }

    /// The work tree itself, to ask more about.
    pub fn repository(&self) -> &Repository {
        &self.repository
    }

    /// The branch HEAD is on; "HEAD" when it is on none.
    pub fn branch(&self) -> &str {
        &self.branch
    }

    /// Commits to push to the branch's upstream; 0 without one.
    pub fn ahead(&self) -> u32 {
        self.ahead
    }

    /// Commits to pull from the branch's upstream; 0 without one.
    pub fn behind(&self) -> u32 {
        self.behind
    }

    /// What was begun here and stopped part way.
    pub fn stopped(&self) -> Option<Doing> {
        self.stopped
    }

    /// How much changed that can be committed here. What changed inside a submodule can't.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The mark of a file or folder, by its full path.
    pub fn mark(&self, path: &Path) -> Option<Mark> {
        self.mark_at(&to_git(self.repository.relative(path)?))
    }

    fn mark_at(&self, path: &[u8]) -> Option<Mark> {
        if path.is_empty() {
            return None;
        }
        self.folder_of(b"").mark_below(path)
    }

    /// The marks of what is in one folder, for a listing of it: much faster than asking for
    /// every full path.
    pub fn folder(&self, folder: &Path) -> Folder<'_> {
        match self.repository.relative(folder) {
            Some(within) => self.folder_of(&to_git(within)),
            None => Folder {
                status: self,
                changed: &[],
                ignored: &[],
                prefix: 0,
            },
        }
    }

    fn folder_of(&self, within: &[u8]) -> Folder<'_> {
        let mut prefix = within.to_vec();
        if !prefix.is_empty() {
            prefix.push(b'/');
        }
        // Inside an ignored folder everything is ignored, and saying it of each says nothing.
        let ignored = if self.has_ignored_above(within) {
            &[]
        } else {
            below(&self.text, &self.ignored, &prefix)
        };
        Folder {
            status: self,
            changed: below(&self.text, &self.changed, &prefix),
            ignored,
            prefix: prefix.len(),
        }
    }

    /// Whether git ignores `path`, as seen from the folder `shown`, which it is in or below.
    /// Inside a folder that is itself ignored nothing is: a listing faded or emptied as a whole
    /// says nothing.
    pub fn is_ignored(&self, path: &Path, shown: &Path) -> bool {
        let Ok(within) = path.strip_prefix(shown) else {
            return false;
        };
        self.folder(shown)
            .is_ignored(within.as_os_str().as_encoded_bytes())
    }

    /// The full paths of what git ignores below `shown`, a folder that is ignored as a whole as
    /// one. Nothing inside an ignored folder, as for [`Self::is_ignored`].
    pub fn ignored_below(&self, shown: &Path) -> impl Iterator<Item = PathBuf> {
        let of = |entry: &Entry| self.root().join(from_git(path_of(&self.text, *entry)));
        self.folder(shown).ignored.iter().map(of)
    }

    fn has_ignored_above(&self, path: &[u8]) -> bool {
        !path.is_empty() && is_listed(&self.text, &self.ignored, path, 0)
    }
}

/// What a [`Status`] says of the things in one folder. Names are bytes, as the disk has them,
/// and may be paths from the folder down.
#[derive(Clone, Copy, Debug)]
pub struct Folder<'a> {
    status: &'a Status,
    changed: &'a [Entry],
    ignored: &'a [Entry],
    /// How much of every path is the folder itself.
    prefix: usize,
}

impl Folder<'_> {
    /// The mark of what is called `name` here.
    pub fn mark(&self, name: &[u8]) -> Option<Mark> {
        self.mark_below(&bytes_to_git(name))
    }

    fn mark_below(&self, name: &[u8]) -> Option<Mark> {
        let text = &self.status.text;
        let name_of = |entry: &Entry| path_of(text, *entry).get(self.prefix..).unwrap_or_default();
        let at = self.changed.partition_point(|entry| name_of(entry) < name);
        let entry = self.changed.get(at)?;
        if name_of(entry) == name {
            return Some(entry.mark);
        }
        // "name-x" and "name.x" sort before "name/x".
        let within = [name, b"/"].concat();
        let rest = self.changed.get(at..).unwrap_or_default();
        let first = rest.partition_point(|entry| name_of(entry) < within.as_slice());
        let below = rest.get(first)?;
        name_of(below).starts_with(&within).then_some(Mark::Inside)
    }

    /// Whether git ignores what is called `name` here, itself or as part of a folder above it.
    pub fn is_ignored(&self, name: &[u8]) -> bool {
        let name = bytes_to_git(name);
        is_listed(&self.status.text, self.ignored, &name, self.prefix)
    }
}

/// Whether `path` or a folder above it is in `list`, whose paths start with `prefix` more bytes.
/// From the top down: what lies deep in an ignored folder is found at its first step.
fn is_listed(text: &[u8], list: &[Entry], path: &[u8], prefix: usize) -> bool {
    if list.is_empty() {
        return false;
    }
    let mut end = 0;
    while end < path.len() {
        let rest = path.get(end + 1..).unwrap_or_default();
        end = memchr(b'/', rest).map_or(path.len(), |k| end + 1 + k);
        let step = path.get(..end).unwrap_or_default();
        let of = |entry: &Entry| path_of(text, *entry).get(prefix..).unwrap_or_default();
        if list.binary_search_by(|entry| of(entry).cmp(step)).is_ok() {
            return true;
        }
    }
    false
}

/// The entries of a sorted list that start with `prefix`.
fn below<'a>(text: &[u8], list: &'a [Entry], prefix: &[u8]) -> &'a [Entry] {
    let from = list.partition_point(|&entry| path_of(text, entry) < prefix);
    let rest = list.get(from..).unwrap_or_default();
    let count = rest.partition_point(|&entry| path_of(text, entry).starts_with(prefix));
    rest.get(..count).unwrap_or_default()
}

fn path_of(text: &[u8], entry: Entry) -> &[u8] {
    text.get(entry.from as usize..entry.to as usize)
        .unwrap_or_default()
}

/// The two letters git gives a path: what is staged, and what the file differs by.
fn mark_of(x: u8, y: u8) -> Mark {
    match (x, y) {
        (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Mark::Conflict,
        (b'?', _) => Mark::Untracked,
        (_, b'M' | b'T') => Mark::Modified,
        (b'R' | b'C', _) => Mark::Renamed,
        (b'D', _) | (_, b'D') => Mark::Deleted,
        _ => Mark::Staged,
    }
}

/// A status that several views share.
pub type Shared = Arc<Status>;

#[cfg(test)]
mod tests;
