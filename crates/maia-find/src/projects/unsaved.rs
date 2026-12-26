use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use maia_base::files;
use maia_base::work::Cancel;

use super::find::{data, line};
use crate::project::Git;

/// The log of stashes, read this far: some ten thousand of them.
const LONGEST: u64 = 2 << 20;

/// What of a project is only on this computer, and what is not here yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unsaved {
    /// Files changed, staged, in conflict or new.
    pub changed: u32,
    /// Commits not pushed.
    pub ahead: u32,
    /// Commits to pull.
    pub behind: u32,
    /// Changes put aside.
    pub stashes: u32,
    /// Whether the branch follows one on a remote; without it nothing is ahead or behind.
    pub upstream: bool,
}

impl Unsaved {
    /// Whether something would be lost with the computer.
    pub fn any(self) -> bool {
        self.changed > 0 || self.ahead > 0 || self.stashes > 0
    }

    /// Reads `git status --porcelain=v2 --branch -z`: lines that begin with `#`, then a record
    /// for each path. That of a renamed file is followed by the old path.
    pub(super) fn from_status(out: &[u8]) -> Self {
        let mut unsaved = Self::default();
        let mut records = out.split(|&byte| byte == 0).filter(|one| !one.is_empty());
        while let Some(record) = records.next() {
            let Some(head) = record.strip_prefix(b"# ") else {
                unsaved.changed = unsaved.changed.saturating_add(1);
                if record.starts_with(b"2 ") {
                    records.next();
                }
                continue;
            };
            unsaved.upstream |= head.starts_with(b"branch.upstream ");
            let counts = head.strip_prefix(b"branch.ab ").unwrap_or_default();
            for count in String::from_utf8_lossy(counts).split_whitespace() {
                if let Some(ahead) = count.strip_prefix('+') {
                    unsaved.ahead = ahead.parse().unwrap_or(0);
                } else if let Some(behind) = count.strip_prefix('-') {
                    unsaved.behind = behind.parse().unwrap_or(0);
                }
            }
        }
        unsaved
    }
}

/// What of the project at `root` is unsaved, as git says now; `None` when it can't.
pub fn unsaved(root: &Path, git: &Git, cancel: &Cancel) -> Option<Unsaved> {
    if cancel.is_cancelled() {
        return None;
    }
    let ask = [
        "status",
        "--porcelain=v2",
        "--branch",
        "-z",
        "--untracked-files=normal",
        "--ignored=no",
    ];
    let out = git(root, &ask, cancel).ok()?;
    Some(Unsaved {
        stashes: stashes(root),
        ..Unsaved::from_status(&out)
    })
}

/// The stashes, counted in their log, which has a line for each.
fn stashes(root: &Path) -> u32 {
    let log = || {
        let data = data(root)?;
        // All work trees of a repository share its stashes.
        let shared = line(&data.join("commondir"));
        let shared = shared.map_or_else(
            || data.clone(),
            |to| data.join(Path::new(OsStr::from_bytes(&to))),
        );
        files::read_start(&shared.join("logs/refs/stash"), LONGEST)
    };
    let log = log().unwrap_or_default();
    let lines = log.split(|&byte| byte == b'\n');
    lines.filter(|line| !line.trim_ascii().is_empty()).count() as u32
}
