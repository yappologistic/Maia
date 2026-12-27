//! What is changed in the files and not committed: the two lists that a commit is made from,
//! and the change of each file.

mod draft;
mod page;

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use maia_base::files::open_plain;

pub use draft::Draft;
pub use page::{OpenFile, Page, Picked};

use crate::act::{Conflict, Doing, conflicts, doing, read_conflicted};
use crate::changed::{Change, ChangedFile, Lines, files};
use crate::diff::{self, Diff, Nothing, is_text};
use crate::git::{Git, beginning, settled};
use crate::locks::OldLock;
use crate::paths::{from_git, to_git};
use crate::repository::Repository;

/// The largest list of changes that is read.
const MOST_OUTPUT: usize = 256 << 20;
/// Untracked files whose lines are counted: a screen or ten of them.
const MOST_COUNTED: usize = 400;
/// What is read for that in all, and of one file.
const MOST_READ: u64 = 64 << 20;
const MOST_OF_ONE: u64 = 4 << 20;

/// The two lists a change can be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    /// In the index, against the last commit: what a commit takes.
    Staged,
    /// In the files, against the index.
    Unstaged,
}

/// What is changed in a work tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// What is in the index and not in the last commit.
    pub staged: Vec<ChangedFile>,
    /// What is in the files and not in the index. Files git doesn't know come last.
    pub unstaged: Vec<ChangedFile>,
    /// The commit HEAD is on; `None` before the first one.
    pub head: Option<String>,
    /// What stopped part way.
    pub doing: Option<Doing>,
    /// What keeps every git from staging and committing, and may have been left there.
    pub lock: Option<OldLock>,
}

impl Work {
    /// Whether nothing is changed.
    pub fn is_empty(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty()
    }

    /// One of the two lists.
    pub fn list(&self, list: List) -> &[ChangedFile] {
        match list {
            List::Staged => &self.staged,
            List::Unstaged => &self.unstaged,
        }
    }

    /// How many files are in conflict. Nothing can be committed while there are any.
    pub fn in_conflict(&self) -> usize {
        let files = self.staged.iter().chain(&self.unstaged);
        files.filter(|file| file.change == Change::Conflict).count()
    }

    /// "2 staged, 3 not staged" with a middle dot between.
    pub fn summary(&self) -> String {
        let files = |n| maia_base::say::count(n, "file", "files");
        match (self.staged.len(), self.unstaged.len()) {
            (0, unstaged) => format!("{} not staged", files(unstaged)),
            (staged, 0) => format!("{} staged", files(staged)),
            (staged, unstaged) => format!("{staged} staged \u{b7} {unstaged} not staged"),
        }
    }

    /// `git status --porcelain=v2 -z --branch`.
    fn parse(told: &[u8]) -> Self {
        let mut work = Self::default();
        let mut records = told.split(|&byte| byte == 0);
        while let Some(record) = records.next() {
            if let Some(commit) = record.strip_prefix(b"# branch.oid ") {
                let commit = String::from_utf8_lossy(commit).into_owned();
                work.head = Some(commit).filter(|commit| commit != "(initial)");
                continue;
            }
            let file = |change, name, from| ChangedFile {
                change,
                path: from_git(name),
                from,
                lines: Some(Lines::default()),
            };
            // How many fields there are before the path, which may hold spaces.
            let fields = match record.first() {
                Some(b'?') => {
                    let name = record.get(2..).unwrap_or_default();
                    work.unstaged.push(file(Change::Untracked, name, None));
                    continue;
                }
                Some(b'1') => 8,
                Some(b'2') => 9,
                Some(b'u') => 10,
                _ => continue,
            };
            let mut parts = record.splitn(fields + 1, |&byte| byte == b' ');
            let letters = parts.nth(1).unwrap_or_default();
            let Some(name) = parts.nth(fields - 2) else {
                continue;
            };
            if fields == 10 {
                work.unstaged.push(file(Change::Conflict, name, None));
                continue;
            }
            let from = if fields == 9 { records.next() } else { None };
            for (letter, list) in letters.iter().zip([&mut work.staged, &mut work.unstaged]) {
                if let Some(change) = Change::of_letter(*letter) {
                    let moved = matches!(change, Change::Renamed | Change::Copied);
                    let from = from.filter(|_| moved).map(from_git);
                    list.push(file(change, name, from));
                }
            }
        }
        // Stable, so each part stays in git's order.
        work.unstaged
            .sort_by_key(|file| file.change == Change::Untracked);
        work
    }

    fn count(&mut self, git: &Git) -> io::Result<()> {
        if !self.staged.is_empty() {
            let base = git.base()?;
            put_counts(
                &mut self.staged,
                files(git, &["diff-index", "--cached", &base, "--"])?,
            );
        }
        let is_tracked = |file: &ChangedFile| file.change != Change::Untracked;
        if self.unstaged.iter().any(is_tracked) {
            put_counts(&mut self.unstaged, files(git, &["diff-files"])?);
        }
        let mut left = MOST_READ;
        let mut counted = 0;
        for file in self.unstaged.iter_mut().filter(|file| !is_tracked(file)) {
            counted += 1;
            file.lines = if counted <= MOST_COUNTED {
                count_lines(&git.repository, &file.path, &mut left)
            } else {
                None
            };
        }
        Ok(())
    }
}

fn put_counts(list: &mut [ChangedFile], counted: Vec<ChangedFile>) {
    let counted = counted.into_iter().map(|file| (file.path, file.lines));
    let counted: HashMap<PathBuf, Option<Lines>> = counted.collect();
    for file in list {
        if let Some(lines) = counted.get(&file.path) {
            file.lines = *lines;
        }
    }
}

/// The lines of a file that git doesn't know; `None` for one that is not text, is too large or
/// is no file.
fn count_lines(repository: &Repository, path: &Path, left: &mut u64) -> Option<Lines> {
    let file = repository.inside(path)?;
    // Not through a link: git would store the link, not what it leads to.
    let about = fs::symlink_metadata(&file).ok()?;
    if !about.is_file() || about.len() > MOST_OF_ONE.min(*left) {
        return None;
    }
    *left -= about.len();
    let mut contents = Vec::new();
    open_plain(&file)?
        .take(MOST_OF_ONE)
        .read_to_end(&mut contents)
        .ok()?;
    if !is_text(&contents) {
        return None;
    }
    let unended = contents.last().is_some_and(|&byte| byte != b'\n');
    let added = memchr::memchr_iter(b'\n', &contents).count() + usize::from(unended);
    Some(Lines {
        added: added as u32,
        removed: 0,
    })
}

/// Reads what is changed. Blocks: for a worker.
pub fn work(repository: &Repository) -> io::Result<Work> {
    let git = Git::open(repository)?;
    let status = git.read()?.most_output(MOST_OUTPUT).args([
        "status",
        "--porcelain=v2",
        "-z",
        "--branch",
        "--untracked-files=normal",
        "--ignored=no",
        "--ignore-submodules=dirty",
    ]);
    let mut work = Work::parse(&settled(status.run()?)?);
    work.count(&git)?;
    work.doing = doing(repository);
    work.lock = OldLock::of(repository);
    Ok(work)
}

/// The change of one file of the two lists.
#[derive(Clone, Debug, Default)]
pub struct WorkDiff {
    /// Its lines.
    pub diff: Diff,
    /// The conflicts of a file that a merge left both sides in, shown in place of lines.
    pub conflicts: Vec<Conflict>,
}

/// Reads the change of one file, whose hunks and lines can be staged or unstaged alone. Blocks:
/// for a worker.
pub fn work_diff(repository: &Repository, file: &ChangedFile, list: List) -> io::Result<WorkDiff> {
    let only = |diff| WorkDiff {
        diff,
        conflicts: Vec::new(),
    };
    match file.change {
        Change::Untracked => return Ok(only(new_file(repository, &file.path))),
        Change::Conflict => return Ok(conflicted(repository, &file.path)),
        _ => {}
    }
    let git = Git::open(repository)?;
    let tool = git.look()?;
    let tool = match list {
        List::Staged => tool.args(["diff-index", "--cached", &git.base()?]),
        List::Unstaged => tool.arg("diff-files"),
    };
    let tool = tool
        .args(["-p", "-M", "--no-color", "--no-ext-diff", "--no-textconv"])
        .args(["--ignore-submodules=dirty", "--"])
        .args(&file.from)
        .arg(&file.path);
    let (raw, is_cut) = beginning(tool, diff::MOST, &repository.cancel)?;
    let mut diff = Diff::parse(raw, is_cut, file.from.is_none());
    if file.change == Change::TypeChanged && diff.nothing == Some(Nothing::NoTextChanged) {
        diff.nothing = Some(Nothing::TypeChanged);
    }
    Ok(only(diff))
}

/// A file that git doesn't know, as one that is all new.
fn new_file(repository: &Repository, path: &Path) -> Diff {
    if to_git(path).ends_with(b"/") {
        return Diff::without_lines(Nothing::Folder);
    }
    let Some(file) = repository.inside(path) else {
        return Diff::without_lines(Nothing::Unreadable);
    };
    if let Ok(target) = fs::read_link(&file) {
        return Diff::of_new_file(target.as_os_str().as_encoded_bytes(), false);
    }
    let mut contents = Vec::new();
    let read =
        open_plain(&file).map(|file| file.take(diff::MOST as u64 + 1).read_to_end(&mut contents));
    if !matches!(read, Some(Ok(_))) {
        return Diff::without_lines(Nothing::Unreadable);
    }
    let is_cut = contents.len() > diff::MOST;
    contents.truncate(diff::MOST);
    if memchr::memmem::find(&contents, b"\r\n").is_some()
        && takes_returns(repository, path).unwrap_or(false)
    {
        contents = with_plain_ends(&contents);
    }
    Diff::of_new_file(&contents, is_cut)
}

/// Whether git takes the `\r\n` of a file as `\n`: because its attributes say so or, where they
/// say nothing, for every text, as git for Windows is set up.
fn takes_returns(repository: &Repository, path: &Path) -> io::Result<bool> {
    let git = Git::open(repository)?;
    let tool = git.read()?.args(["check-attr", "-z", "text", "eol", "--"]);
    let said = settled(tool.arg(path).run()?)?;
    // The path, an attribute and its value, over and over.
    let mut values = said.split(|&byte| byte == 0).skip(2).step_by(3);
    let (text, eol) = (values.next(), values.next());
    let is_said = |value: Option<&[u8]>| value.is_some_and(|value| value != b"unspecified");
    Ok(if is_said(text) {
        text != Some(b"unset")
    } else {
        is_said(eol) || git.settings.converts_ends()
    })
}

fn with_plain_ends(text: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(text.len());
    for line in text.split_inclusive(|&byte| byte == b'\n') {
        match line.strip_suffix(b"\r\n") {
            Some(line) => plain.extend([line, b"\n"].concat()),
            None => plain.extend(line),
        }
    }
    plain
}

fn conflicted(repository: &Repository, path: &Path) -> WorkDiff {
    match read_conflicted(repository, path) {
        Ok(text) => {
            let conflicts = conflicts(&text);
            let nothing = conflicts.is_empty().then_some(Nothing::Settled);
            WorkDiff {
                diff: nothing.map(Diff::without_lines).unwrap_or_default(),
                conflicts,
            }
        }
        Err(_) => WorkDiff {
            diff: Diff::without_lines(Nothing::Unreadable),
            conflicts: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests;
