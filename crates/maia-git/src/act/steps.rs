//! A merge, rebase, cherry-pick or revert that stopped part way: what it is, and carrying it
//! on, skipping a commit or giving it up.

use std::collections::BTreeSet;
use std::io;

use maia_base::files::read_start;

use super::commit::parent;
use super::{COMMITTING, Refused};
use crate::git::{Change, Git, Hooks, said, settled};
use crate::guard::{OwnProgram, Runs};
use crate::repository::{Repository, odd};
use crate::versions::Versions;
use crate::words::name_some;

/// The steps of a rebase of ten thousand commits.
const LONGEST_NOTE: u64 = 4 << 20;

/// What a work tree is in the middle of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Doing {
    /// Two branches are being joined.
    Merge,
    /// Commits are being made again on another one.
    Rebase,
    /// A commit's change is being made again here.
    CherryPick,
    /// A commit's change is being undone.
    Revert,
}

impl Doing {
    /// "Merging"
    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merging",
            Self::Rebase => "Rebasing",
            Self::CherryPick => "Cherry-picking",
            Self::Revert => "Reverting",
        }
    }

    /// Whether there is a commit that can be left out. A merge has none.
    pub fn can_skip(self) -> bool {
        self != Self::Merge
    }

    /// The git command that carries it on or gives it up.
    fn command(self) -> &'static str {
        match self {
            Self::Rebase => "rebase",
            Self::Merge => "merge",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

/// What the work tree is in the middle of, from the notes git keeps meanwhile. Looks at a few
/// files and runs nothing.
pub fn doing(repository: &Repository) -> Option<Doing> {
    let notes = repository.git_folder()?;
    let has = |name: &str| notes.join(name).exists();
    // The second is also where "git am" has its patches, which is no rebase.
    if has("rebase-merge") || has("rebase-apply") && !has("rebase-apply/applying") {
        Some(Doing::Rebase)
    } else if has("MERGE_HEAD") {
        Some(Doing::Merge)
    } else if has("CHERRY_PICK_HEAD") {
        Some(Doing::CherryPick)
    } else if has("REVERT_HEAD") {
        Some(Doing::Revert)
    } else {
        None
    }
}

/// Programs that the notes themselves name. A repository can come with a rebase half done whose
/// next step is a command, or with a merge strategy that is a program in it.
pub(crate) fn next_steps(repository: &Repository) -> io::Result<Vec<OwnProgram>> {
    let Some(notes) = repository.git_folder() else {
        return Ok(Vec::new());
    };
    let read = |name: &str| {
        let path = notes.join(name);
        if !path.exists() {
            return Ok(String::new());
        }
        let note = read_start(&path, LONGEST_NOTE + 1).filter(|n| n.len() as u64 <= LONGEST_NOTE);
        let note = note.ok_or_else(|| odd("Its notes on what is in progress can't be read"))?;
        Ok::<_, io::Error>(String::from_utf8_lossy(&note).into_owned())
    };
    let mut found = Vec::new();
    let mut add = |setting: &str, command: &str| {
        found.push(OwnProgram {
            runs: Runs::OnGoingOn,
            setting: setting.to_owned(),
            command: command.to_owned(),
            submodule: None,
            versions: Versions::default(),
        });
    };
    let steps = "rebase-merge/git-rebase-todo";
    for step in read(steps)?.lines() {
        let step = step.trim_start();
        let (verb, command) = step.split_once([' ', '\t']).unwrap_or((step, ""));
        if matches!(verb, "exec" | "x") {
            add(steps, command.trim());
        }
    }
    for note in ["rebase-merge/strategy", "sequencer/opts"] {
        for line in read(note)?.lines() {
            let strategy = match (note, line.split_once('=')) {
                ("sequencer/opts", Some((name, value))) if name.trim() == "strategy" => value,
                ("sequencer/opts", _) => continue,
                _ => line,
            };
            let strategy = strategy.trim().trim_matches('"');
            let known = [
                "",
                "ort",
                "recursive",
                "resolve",
                "octopus",
                "ours",
                "subtree",
            ];
            if !known.contains(&strategy) {
                add(note, strategy);
            }
        }
    }
    Ok(found)
}

fn in_progress(git: &Git) -> Result<Doing, Refused> {
    doing(&git.repository).ok_or_else(|| Refused::because("Nothing is in progress."))
}

/// Whether what is in progress has stopped at conflicts, again or still.
pub(super) fn is_stuck(git: &Git) -> io::Result<bool> {
    Ok(doing(&git.repository).is_some() && git.has_conflicts()?)
}

/// Finishes what was stopped, once nothing is left in conflict.
pub(super) fn go_on(git: &Git, change: &Change<'_>) -> Result<String, Refused> {
    let doing = in_progress(git)?;
    if git.has_conflicts()? {
        return Err(Refused::because("Some files are still in conflict."));
    }
    let tool = change.tool(Hooks::On)?.timeout(COMMITTING);
    let answer = match doing {
        // git lists the files that were in conflict in the message, as comments that an editor's
        // user never sees in the commit. Without an editor they have to be taken out here.
        Doing::Merge => tool.args(["commit", "--no-edit", "--cleanup=strip", "-q"]),
        _ => tool.args([doing.command(), "--continue"]),
    };
    let done = said(&answer.run()?);
    if is_stuck(git)? {
        return Err(Refused::Conflicts);
    }
    done?;
    if let Some(still) = super::steps::doing(&git.repository) {
        return Err(Refused::because(format!(
            "{} has more to do. Look at what is staged, then continue.",
            still.label()
        )));
    }
    let what = match doing {
        Doing::Merge => "merge",
        Doing::Rebase => "rebase",
        Doing::CherryPick => "cherry-pick",
        Doing::Revert => "revert",
    };
    Ok(format!("Finished the {what}"))
}

/// Gives up: everything goes back to where it was before.
pub(super) fn abort(git: &Git, change: &Change<'_>) -> Result<String, Refused> {
    let doing = in_progress(git)?;
    let tool = change.tool(Hooks::Off)?.args([doing.command(), "--abort"]);
    said(&tool.run()?)?;
    Ok(format!(
        "Stopped {} and went back",
        doing.label().to_lowercase()
    ))
}

/// Changed files that the commit it stopped at has no part in, and that git would put back with
/// those it does.
fn beside(git: &Git, change: &Change<'_>, doing: Doing) -> Result<Vec<String>, Refused> {
    let names = |args: &[&str], of: &[&str]| -> io::Result<BTreeSet<Vec<u8>>> {
        let tool = change.tool(Hooks::Off)?.args(args);
        let tool = tool.args(["--no-renames", "--name-only", "-z"]).args(of);
        let said = settled(tool.arg("--").run()?)?;
        let names = said.split(|&byte| byte == 0);
        Ok(names
            .filter(|name| !name.is_empty())
            .map(<[u8]>::to_vec)
            .collect())
    };
    let since: &[&str] = match doing {
        // A rebase puts back all files.
        Doing::Rebase => &["diff", "--no-ext-diff"],
        // The others leave alone what is not staged.
        _ => &["diff", "--no-ext-diff", "--cached"],
    };
    let mut others = names(since, &[&git.base()?])?;
    // What git itself wrote when it stopped, also where a file has another name here.
    if let Some(wrote) = git.line(["rev-parse", "--verify", "-q", "AUTO_MERGE^{tree}"])? {
        let changed = names(since, &[&wrote])?;
        others.retain(|name| changed.contains(name));
    }
    let at = match doing {
        Doing::Rebase => "REBASE_HEAD",
        Doing::Merge => "MERGE_HEAD",
        Doing::CherryPick => "CHERRY_PICK_HEAD",
        Doing::Revert => "REVERT_HEAD",
    };
    if let Some(at) = git.commit(at)? {
        let own = names(&["diff-tree", "-r"], &[&parent(git, &at)?, &at])?;
        others.retain(|name| !own.contains(name));
    }
    Ok(others
        .iter()
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect())
}

/// Leaves out the commit it stopped at. What was settled of it is lost, and nothing else.
pub(super) fn skip(git: &Git, change: &Change<'_>) -> Result<String, Refused> {
    let doing = in_progress(git)?;
    if !doing.can_skip() {
        return Err(Refused::because("A merge has no commit to skip."));
    }
    let others = beside(git, change, doing)?;
    if !others.is_empty() {
        let others: Vec<&str> = others.iter().map(String::as_str).collect();
        return Err(Refused::because(format!(
            "Skipping would throw away your changes to {}, which have nothing to do with that \
             commit. Copy them elsewhere first, or settle the conflicts and continue.",
            name_some(&others)
        )));
    }
    let tool = change.tool(Hooks::On)?.timeout(COMMITTING);
    let done = said(&tool.args([doing.command(), "--skip"]).run()?);
    if is_stuck(git)? {
        return Err(Refused::Conflicts);
    }
    done?;
    Ok("Skipped that commit".into())
}
