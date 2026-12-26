//! What a commit changed, or what differs between two: the message, the files, the change of
//! each, and the files as they were.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use maia_base::names::from_bytes;
use maia_fs::kind::Kind;

use crate::changed::{Change, ChangedFile, files};
use crate::diff::{self, Diff, Nothing, is_text};
use crate::git::{Git, beginning, settled};
use crate::history::Commit;
use crate::paths::to_git;
use crate::repository::{Repository, odd};

/// A message longer than this is cut. Most are a few lines.
const LONGEST_MESSAGE: usize = 64 << 10;
/// Larger pictures are not read: a few would fill the memory.
const LARGEST_PICTURE: usize = 32 << 20;

/// Two versions of everything that are compared.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Between {
    /// The commit with the old version; `None` for nothing at all, before the first commit.
    old: Option<String>,
    new: String,
}

/// One side of what is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Version {
    /// Before the change.
    Old,
    /// After it.
    New,
}

impl Between {
    /// A commit and the one it was made on. A merge shows what it brought in.
    pub fn commit(commit: Commit<'_>) -> Self {
        Self {
            old: commit.parents().next().map(str::to_owned),
            new: commit.hash().to_owned(),
        }
    }

    /// Two commits, by their full names.
    pub fn two(old: &str, new: &str) -> Self {
        Self {
            old: Some(old.to_owned()),
            new: new.to_owned(),
        }
    }

    /// The names for git, which must be names and nothing it could take for an option.
    fn arguments(&self) -> io::Result<[&str; 2]> {
        let is_name = |name: &str| name.len() >= 7 && name.bytes().all(|b| b.is_ascii_hexdigit());
        if is_name(&self.new) && self.old.as_deref().is_none_or(is_name) {
            Ok([self.old.as_deref().unwrap_or("--root"), &self.new])
        } else {
            Err(odd("That is no commit"))
        }
    }

    /// `commit:path`, the name git has for a file in a commit.
    fn file(&self, file: &ChangedFile, version: Version) -> Option<OsString> {
        let (commit, path) = match version {
            Version::Old => (self.old.as_ref()?, file.from.as_ref().unwrap_or(&file.path)),
            Version::New => (&self.new, &file.path),
        };
        let mut name = OsString::from(format!("{commit}:"));
        name.push(from_bytes(to_git(path).into_owned()));
        Some(name)
    }
}

/// The files of a change, with what their list needs to be drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    /// The message without its first line.
    pub body: String,
    /// In git's order, by path.
    pub files: Vec<ChangedFile>,
    /// Lines added and removed in all.
    pub added: u64,
    /// See `added`.
    pub removed: u64,
}

impl Details {
    fn of(body: String, files: Vec<ChangedFile>) -> Self {
        let sum = |of: fn(&ChangedFile) -> u32| files.iter().map(|file| u64::from(of(file))).sum();
        Self {
            added: sum(|file| file.lines.map_or(0, |lines| lines.added)),
            removed: sum(|file| file.lines.map_or(0, |lines| lines.removed)),
            body,
            files,
        }
    }

    /// "5 files changed"
    pub fn summary(&self) -> String {
        let files = maia_base::say::count(self.files.len(), "file", "files");
        format!("{files} changed")
    }
}

/// The message and the files of a commit. Blocks: for a worker.
pub fn details(repository: &Repository, commit: &Between) -> io::Result<Details> {
    let [old, new] = commit.arguments()?;
    let git = Git::open(repository)?;
    let message = git
        .read()?
        .args(["show", "-s", "--encoding=UTF-8", "--format=%b", new]);
    let (body, _) = beginning(message, LONGEST_MESSAGE, &repository.cancel)?;
    let files = files(&git, &["diff-tree", "--no-commit-id", old, new])?;
    let body = String::from_utf8_lossy(&body).trim().to_owned();
    Ok(Details::of(body, files))
}

/// The files that differ between two commits. Blocks: for a worker.
pub fn files_between(repository: &Repository, between: &Between) -> io::Result<Details> {
    let [old, new] = between.arguments()?;
    let git = Git::open(repository)?;
    let files = files(&git, &["diff-tree", "--no-commit-id", old, new])?;
    Ok(Details::of(String::new(), files))
}

/// How one file changed. Blocks: for a worker.
pub fn file_diff(
    repository: &Repository,
    between: &Between,
    file: &ChangedFile,
) -> io::Result<Diff> {
    let git = Git::open(repository)?;
    let tool = git
        .look()?
        .args(["diff-tree", "-p", "-M", "--no-commit-id", "--no-color"])
        .args(["--no-ext-diff", "--no-textconv"])
        .args(between.arguments()?)
        .arg("--")
        .arg(&file.path)
        .args(&file.from);
    let (raw, is_cut) = beginning(tool, diff::MOST, &repository.cancel)?;
    let mut diff = Diff::parse(raw, is_cut, false);
    if file.change == Change::TypeChanged && diff.nothing == Some(Nothing::NoTextChanged) {
        diff.nothing = Some(Nothing::TypeChanged);
    }
    Ok(diff)
}

/// Whether a file is shown as a picture, its old and new version side by side, rather than by
/// its lines. Its name decides.
pub fn is_picture(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    Kind::of(name, false, false) == Kind::Picture
}

/// The bytes of one version of a changed picture, to be decoded by whoever shows it. `None`
/// where the file wasn't there or is too large. Blocks: for a worker.
pub fn picture(
    repository: &Repository,
    between: &Between,
    file: &ChangedFile,
    version: Version,
) -> io::Result<Option<Vec<u8>>> {
    between.arguments()?;
    let gone = match version {
        Version::Old => file.change == Change::Added,
        Version::New => file.change == Change::Deleted,
    };
    let Some(name) = between.file(file, version).filter(|_| !gone) else {
        return Ok(None);
    };
    let git = Git::open(repository)?;
    let tool = git.look()?.args(["cat-file", "blob"]).arg(name);
    let (bytes, is_cut) = beginning(tool, LARGEST_PICTURE, &repository.cancel)?;
    Ok((!is_cut && !bytes.is_empty()).then_some(bytes))
}

/// A file as it was in a commit.
#[derive(Clone, Debug)]
pub enum Contents {
    /// Text, line by line.
    Text(Text),
    /// The bytes of a picture, not decoded.
    Picture(Vec<u8>),
    /// Nothing to show, and why.
    Nothing(Nothing),
}

/// Lines of text, kept in one piece.
#[derive(Clone, Debug, Default)]
pub struct Text {
    all: String,
    ends: Vec<u32>,
    /// There is more than was read.
    pub is_cut: bool,
}

impl Text {
    fn of(bytes: &[u8], is_cut: bool) -> Self {
        let mut text = Self {
            is_cut,
            ..Self::default()
        };
        for line in bytes.split_inclusive(|&byte| byte == b'\n') {
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            text.all.push_str(&diff::shown(line));
            text.ends.push(text.all.len() as u32);
        }
        text
    }

    /// How many lines there are.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// A line as it is shown: tabs as four spaces, cut where it is longer than any screen.
    pub fn line(&self, at: usize) -> &str {
        let end = |at: usize| self.ends.get(at).map(|&end| end as usize);
        let start = at.checked_sub(1).and_then(end).unwrap_or(0);
        let line = end(at).and_then(|end| self.all.get(start..end));
        line.unwrap_or_default()
    }
}

/// A file as of a commit. One that the commit deleted is shown as it was just before. Blocks:
/// for a worker.
pub fn contents(
    repository: &Repository,
    between: &Between,
    file: &ChangedFile,
) -> io::Result<Contents> {
    between.arguments()?;
    let version = if file.change == Change::Deleted {
        Version::Old
    } else {
        Version::New
    };
    let Some(name) = between.file(file, version) else {
        return Ok(Contents::Nothing(Nothing::DeletedHere));
    };
    let git = Git::open(repository)?;
    // A submodule is a commit, and that is in another repository.
    let kind = git.look()?.args(["cat-file", "-t"]).arg(&name);
    if settled(kind.run()?)?.trim_ascii() != b"blob" {
        return Ok(Contents::Nothing(Nothing::Binary));
    }
    let as_picture = is_picture(&file.path);
    let most = if as_picture {
        LARGEST_PICTURE
    } else {
        diff::MOST
    };
    let tool = git.look()?.args(["cat-file", "blob"]).arg(&name);
    let (bytes, is_cut) = beginning(tool, most, &repository.cancel)?;
    Ok(match (as_picture, is_cut) {
        (true, true) => Contents::Nothing(Nothing::TooLarge),
        (true, false) => Contents::Picture(bytes),
        (false, _) if !is_text(&bytes) => Contents::Nothing(Nothing::Binary),
        (false, _) => Contents::Text(Text::of(&bytes, is_cut)),
    })
}

#[cfg(test)]
mod tests;
