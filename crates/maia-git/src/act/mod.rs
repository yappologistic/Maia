//! What is changed in a work tree when the person asks: staging and committing, branches and
//! tags, making commits again or undoing them, merging, the stash, and sending and fetching.
//!
//! [`run`] makes one change and says what came of it. Nothing is pushed, discarded or reset but
//! by the [`Op`] that says so. What would lose work asks for proof that the person saw what is
//! at stake ([`Discard`], [`Replace`], [`UnmergedBranch`]), and keeps it where it can be found.

mod branch;
mod commit;
mod conflicts;
mod index;
mod refused;
mod steps;
mod sync;
mod undo;
mod worker;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use conflicts::{Conflict, Side};
pub(crate) use conflicts::{conflicts, read as read_conflicted};
pub use refused::{Refused, Replace, UnmergedBranch};
pub(crate) use steps::next_steps;
pub use steps::{Doing, doing};
pub use sync::Pull;
pub use undo::Discard;
pub use worker::{Changes, Finished};

use crate::branches::Stash;
use crate::diff::Patch;
use crate::git::Git;
use crate::guard::{OwnProgram, Runs};
use crate::hooks;
use crate::repository::Repository;

/// How long a commit may take: hooks can run a whole test suite.
const COMMITTING: Duration = Duration::from_secs(600);
/// Slow lines and large repositories get their time; a hang doesn't last.
const NETWORK: Duration = Duration::from_secs(600);

/// Moves a file to the trash.
pub type Trash<'a> = &'a (dyn Fn(&Path) -> io::Result<()> + Sync);

/// A change to make. Paths are from the top of the work tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Puts files into the index as they are; a deleted one and an untracked folder too. For
    /// one in conflict this says that it is settled.
    Stage(Vec<PathBuf>),
    /// Takes files out of the index again; the files stay as they are.
    Unstage(Vec<PathBuf>),
    /// Stages every change there is.
    StageAll,
    /// Unstages every change there is.
    UnstageAll,
    /// A hunk or some of its lines, into the index or out of it.
    Part(Patch),
    /// Gives up the changes to a file. They are kept in the stash, an untracked file in the
    /// trash.
    Discard(Discard),
    /// Commits what is staged.
    Commit {
        /// The first line of the message.
        summary: String,
        /// The rest.
        body: String,
        /// Makes the last commit anew instead of adding one.
        amend: bool,
    },
    /// Switches to a local branch.
    Switch(String),
    /// Switches to a new branch at HEAD.
    Create(String),
    /// Switches to a new local branch that follows a remote's: "origin/topic".
    Track(String),
    /// Switches to a commit itself, on no branch.
    Checkout(String),
    /// Makes a branch at a commit.
    Branch {
        /// The new branch.
        name: String,
        /// The commit.
        at: String,
        /// Whether to switch to it.
        switch: bool,
    },
    /// Gives a branch another name.
    RenameBranch {
        /// The name it has.
        from: String,
        /// The name it gets.
        to: String,
    },
    /// Deletes a branch. One whose commits are on no other is kept, and the refusal says so.
    DeleteBranch(String),
    /// Deletes a branch although its commits are on no other.
    DeleteUnmerged(UnmergedBranch),
    /// Puts a tag on a commit, with a message when there is one.
    Tag {
        /// The new tag.
        name: String,
        /// The commit.
        at: String,
        /// What it says, or nothing.
        message: String,
    },
    /// Deletes a tag here. A remote keeps it.
    DeleteTag(String),
    /// Makes a commit's change again on HEAD. That of a merge is the one against its first
    /// parent.
    CherryPick(String),
    /// Undoes a commit's change with a new commit; for a merge as above.
    Revert(String),
    /// Moves the branch to a commit. The files stay as they are.
    ResetBranch(String),
    /// Moves the branch and the files to a commit. What wasn't committed is kept in the stash.
    ResetFiles(String),
    /// Brings back what a stash holds.
    StashApply(Stash),
    /// The same, and drops the stash when that went well.
    StashPop(Stash),
    /// Drops a stash.
    StashDrop(Stash),
    /// Gets what is new on every remote, without changing any branch here.
    Fetch,
    /// Gets what is new on the branch's upstream and joins it with the branch.
    Pull(Pull),
    /// Sends the branch to its upstream, or publishes one that has none.
    Push,
    /// Sends the branch and replaces what its upstream has.
    PushReplacing(Replace),
    /// Merges a branch, local or a remote's, into the one HEAD is on.
    Merge(String),
    /// Settles one conflict in a file.
    Settle {
        /// The file.
        path: PathBuf,
        /// Which of its conflicts, from 0.
        at: usize,
        /// The conflict as it was shown.
        seen: Conflict,
        /// The side to keep.
        side: Side,
    },
    /// Goes on with what stopped part way.
    Continue,
    /// Leaves out the commit it stopped at.
    Skip,
    /// Gives it up and goes back.
    Abort,
    /// A change to the branch HEAD was on when the person was asked, which was named to them. It
    /// is refused when HEAD is on another one by now.
    On {
        /// The branch.
        branch: String,
        /// The change.
        op: Box<Op>,
    },
}

impl Op {
    /// The same change, but only while HEAD is on `branch`.
    #[must_use]
    pub fn on(self, branch: impl Into<String>) -> Self {
        Self::On {
            branch: branch.into(),
            op: Box::new(self),
        }
    }

    /// The programs git would run for it, of the kinds a repository's own settings can name.
    fn runs(&self) -> &'static [Runs] {
        use Runs::{OnFiles, OnGoingOn, OnMerge, OnNetwork, OnSigning};
        match self {
            Self::Stage(_)
            | Self::StageAll
            | Self::Settle { .. }
            | Self::Discard(_)
            | Self::Switch(_)
            | Self::Create(_)
            | Self::Track(_)
            | Self::Checkout(_)
            | Self::Branch { switch: true, .. }
            | Self::ResetFiles(_)
            | Self::Abort => &[OnFiles],
            Self::Part(_)
            | Self::Unstage(_)
            | Self::UnstageAll
            | Self::Branch { switch: false, .. }
            | Self::RenameBranch { .. }
            | Self::DeleteBranch(_)
            | Self::DeleteUnmerged(_)
            | Self::DeleteTag(_)
            | Self::ResetBranch(_)
            | Self::StashDrop(_) => &[],
            Self::Commit { .. } | Self::Tag { .. } => &[OnSigning],
            Self::StashApply(_) | Self::StashPop(_) => &[OnFiles, OnMerge],
            Self::CherryPick(_) | Self::Revert(_) | Self::Merge(_) => {
                &[OnFiles, OnMerge, OnSigning]
            }
            Self::Fetch => &[OnNetwork],
            Self::Push | Self::PushReplacing(_) => &[OnNetwork, OnSigning],
            Self::Pull(_) => &[OnFiles, OnMerge, OnNetwork, OnSigning],
            Self::Continue | Self::Skip => &[OnFiles, OnMerge, OnSigning, OnGoingOn],
            Self::On { op, .. } => op.runs(),
        }
    }

    /// The hooks git would run for it.
    fn hooks(&self) -> &'static [&'static str] {
        match self {
            Self::Switch(_)
            | Self::Create(_)
            | Self::Track(_)
            | Self::Checkout(_)
            | Self::Branch { switch: true, .. } => hooks::SWITCHING,
            Self::Commit { .. } | Self::CherryPick(_) | Self::Revert(_) => hooks::COMMITTING,
            Self::Merge(_) => hooks::MERGING,
            Self::Fetch => hooks::FETCHING,
            Self::Push | Self::PushReplacing(_) => hooks::PUSHING,
            Self::Pull(_) | Self::Continue | Self::Skip => hooks::JOINING,
            Self::On { op, .. } => op.hooks(),
            _ => &[],
        }
    }

    /// Whether it only moves changes between the files and the index.
    pub fn is_staging(&self) -> bool {
        matches!(
            self,
            Self::Stage(_)
                | Self::StageAll
                | Self::Unstage(_)
                | Self::UnstageAll
                | Self::Part(_)
                | Self::Settle { .. }
        )
    }

    /// What to say while it runs, for those that take their time.
    pub fn doing(&self) -> Option<&'static str> {
        match self {
            Self::Fetch => Some("Fetching\u{2026}"),
            Self::Pull(_) => Some("Pulling\u{2026}"),
            Self::Push | Self::PushReplacing(_) => Some("Pushing\u{2026}"),
            Self::Merge(_) => Some("Merging\u{2026}"),
            Self::Commit { .. } => Some("Committing\u{2026}"),
            Self::Continue => Some("Continuing\u{2026}"),
            Self::Skip => Some("Skipping\u{2026}"),
            Self::On { op, .. } => op.doing(),
            _ => None,
        }
    }

    /// Whether HEAD, a branch or a tag may have moved now that it ended like this, so that the
    /// history is to be read again.
    pub fn moved(&self, result: &Result<String, Refused>) -> bool {
        let could = !matches!(
            self,
            Self::Stage(_)
                | Self::Unstage(_)
                | Self::StageAll
                | Self::UnstageAll
                | Self::Part(_)
                | Self::Discard(_)
                | Self::StashApply(_)
                | Self::StashPop(_)
                | Self::StashDrop(_)
                | Self::Settle { .. }
        );
        // A refused change moved nothing, unless it got as far as a conflict.
        could && matches!(result, Ok(_) | Err(Refused::Conflicts))
    }
}

/// Makes a change and says what came of it, in plain words. `agreed` holds the repository's own
/// programs that the person agreed to run; empty until [`Refused::OwnPrograms`] asked. Blocks
/// for as long as it takes, minutes for a push over a slow line: for a worker. When the
/// repository's [`until`](Repository::until) is given, git is asked to end and tidies up.
pub fn run(
    repository: &Repository,
    op: &Op,
    agreed: &[OwnProgram],
    trash: Trash<'_>,
) -> Result<String, Refused> {
    let git = Git::open(repository)?;
    if let Op::On { branch, op } = op {
        is_on(&git, branch)?;
        return run(repository, op, agreed, trash);
    }
    if let Op::Discard(discard) = op
        && discard.is_untracked()
    {
        return undo::to_trash(&git, discard, trash);
    }
    let change = git.change(op.runs(), op.hooks(), agreed)?;
    let (git, change) = (&git, &change);
    match op {
        Op::Stage(paths) => index::stage(git, change, paths),
        Op::Unstage(paths) => index::unstage(git, change, paths),
        Op::StageAll => index::stage_all(git, change),
        Op::UnstageAll => index::unstage_all(git, change),
        Op::Part(patch) => index::apply(change, patch),
        Op::Discard(discard) => undo::to_stash(git, change, discard),
        Op::Commit {
            summary,
            body,
            amend,
        } => commit::commit(git, change, summary, body, *amend),
        Op::Switch(name) => branch::switch(change, name),
        Op::Create(name) => branch::create(git, change, name, None, true),
        Op::Track(name) => branch::track(change, name),
        Op::Checkout(at) => branch::checkout(change, at),
        Op::Branch { name, at, switch } => branch::create(git, change, name, Some(at), *switch),
        Op::RenameBranch { from, to } => branch::rename(git, change, from, to),
        Op::DeleteBranch(name) => branch::delete(git, change, name),
        Op::DeleteUnmerged(branch) => branch::delete_unmerged(git, change, branch),
        Op::Tag { name, at, message } => branch::tag(git, change, name, at, message),
        Op::DeleteTag(name) => branch::delete_tag(change, name),
        Op::CherryPick(hash) => commit::cherry_pick(git, change, hash),
        Op::Revert(hash) => commit::revert(git, change, hash),
        Op::ResetBranch(to) => undo::reset_branch(git, change, to),
        Op::ResetFiles(to) => undo::reset_files(git, change, to),
        Op::StashApply(stash) => undo::stash(git, change, stash, "apply"),
        Op::StashPop(stash) => undo::stash(git, change, stash, "pop"),
        Op::StashDrop(stash) => undo::stash(git, change, stash, "drop"),
        Op::Fetch => sync::fetch(git, change),
        Op::Pull(how) => sync::pull(git, change, *how),
        Op::Push => sync::push(git, change, None),
        Op::PushReplacing(replace) => sync::push(git, change, Some(replace)),
        Op::Merge(what) => sync::merge(git, change, named(what)?),
        Op::Settle {
            path,
            at,
            seen,
            side,
        } => conflicts::settle(git, change, path, *at, seen, *side),
        Op::Continue => steps::go_on(git, change),
        Op::Skip => steps::skip(git, change),
        Op::Abort => steps::abort(git, change),
        // It was unpacked above.
        Op::On { op, .. } => run(repository, op, agreed, trash),
    }
}

/// Refuses when HEAD is on another branch than `branch`, or on none.
fn is_on(git: &Git, branch: &str) -> Result<(), Refused> {
    let now = git.line(["symbolic-ref", "-q", "HEAD"])?;
    let now = now.as_deref().and_then(|now| now.strip_prefix("refs/"));
    // With a tag of the same name git calls the branch "heads/main".
    if now.is_some_and(|now| now == branch || now.strip_prefix("heads/") == Some(branch)) {
        return Ok(());
    }
    let now = now.map(|now| now.strip_prefix("heads/").unwrap_or(now));
    let now = now.map_or("on no branch".into(), |now| format!("on {now}"));
    Err(Refused::because(format!(
        "This was meant for {branch}, but the work tree is {now} by now. Look again."
    )))
}

/// The first digits of a commit's name, or a name as it is.
fn short(name: &str) -> &str {
    if name.len() >= 40 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
        name.get(..7).unwrap_or(name)
    } else {
        name
    }
}

/// A branch, tag or commit as git is given it: never something it takes for an option.
fn named(name: &str) -> Result<&str, Refused> {
    if name.is_empty() || name.starts_with('-') || name.contains(['\0', '\n']) {
        return Err(Refused::because(format!("git doesn't know {name:?}")));
    }
    Ok(name)
}

/// The last part of a path, as it is shown.
fn last_part(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
