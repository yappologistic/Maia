//! Making commits: a new one, the last one anew, one from elsewhere again, or one that undoes
//! another.

use std::io;

use super::steps::{self, Doing, doing};
use super::undo::keeps_untracked;
use super::{COMMITTING, Refused, named, short};
use crate::git::{Change, Git, Hooks, said};

pub(super) fn commit(
    git: &Git,
    change: &Change<'_>,
    summary: &str,
    body: &str,
    amend: bool,
) -> Result<String, Refused> {
    let summary = summary.trim();
    if summary.is_empty() {
        return Err(Refused::because("Write a summary first"));
    }
    if !amend && doing(&git.repository) != Some(Doing::Merge) && !has_staged(git)? {
        return Err(Refused::because("Nothing is staged"));
    }
    let body = body.trim();
    let message = if body.is_empty() {
        format!("{summary}\n")
    } else {
        format!("{summary}\n\n{body}\n")
    };
    let tool = change.tool(Hooks::On)?.timeout(COMMITTING).input(message);
    // What was typed is the message as it is, lines that start with a # too.
    let mut tool = tool.args(["commit", "-q", "--cleanup=whitespace", "-F", "-"]);
    if amend {
        tool = tool.arg("--amend");
    }
    said(&tool.run()?)?;
    let name = git.line(["log", "-1", "--format=%h", "HEAD", "--"])?;
    let verb = if amend { "Amended" } else { "Committed" };
    Ok(format!("{verb} {}", name.unwrap_or_default()))
}

fn has_staged(git: &Git) -> io::Result<bool> {
    let base = git.base()?;
    let args = ["diff-index", "--cached", "--quiet", &base, "--"];
    let answer = git.read()?.args(args).run()?;
    // 1 for a difference; anything else is a trouble that the commit will name.
    Ok(!answer.ok())
}

/// The commit and whether it is a merge.
fn look_up(git: &Git, name: &str) -> Result<(String, bool), Refused> {
    let unknown = || Refused::because(format!("git doesn't know {}", short(name)));
    let hash = git.commit(named(name)?)?.ok_or_else(unknown)?;
    let second = git.commit(&format!("{hash}^2"))?;
    Ok((hash, second.is_some()))
}

/// The commit before `hash`, the first of a merge's, or the empty tree before the first one.
pub(super) fn parent(git: &Git, hash: &str) -> io::Result<String> {
    match git.commit(&format!("{hash}^"))? {
        Some(before) => Ok(before),
        None => git.empty_tree(),
    }
}

pub(super) fn cherry_pick(git: &Git, change: &Change<'_>, name: &str) -> Result<String, Refused> {
    let (hash, is_merge) = look_up(git, name)?;
    let onto = git.branch()?.unwrap_or_else(|| "HEAD".into());
    let shown = short(&hash);
    let is_there = ["merge-base", "--is-ancestor", &hash, "HEAD"];
    if git.read()?.args(is_there).run()?.ok() {
        return Err(Refused::because(format!("{shown} is already on {onto}.")));
    }
    keeps_untracked(git, "The cherry-pick", &parent(git, &hash)?, &hash)?;
    let mut tool = change
        .tool(Hooks::On)?
        .timeout(COMMITTING)
        .arg("cherry-pick");
    if is_merge {
        tool = tool.args(["-m", "1"]);
    }
    match said(&tool.arg(&hash).run()?) {
        Ok(_) => Ok(format!("Cherry-picked {shown} onto {onto}")),
        Err(error) => {
            let nothing = format!("{onto} already has what {shown} changes.");
            Err(stopped(git, change, error, Doing::CherryPick, nothing)?)
        }
    }
}

pub(super) fn revert(git: &Git, change: &Change<'_>, name: &str) -> Result<String, Refused> {
    let (hash, is_merge) = look_up(git, name)?;
    let shown = short(&hash);
    keeps_untracked(git, "The revert", &hash, &parent(git, &hash)?)?;
    let tool = change.tool(Hooks::On)?.timeout(COMMITTING);
    let mut tool = tool.args(["revert", "--no-edit"]);
    if is_merge {
        tool = tool.args(["-m", "1"]);
    }
    match said(&tool.arg(&hash).run()?) {
        Ok(_) => Ok(format!("Reverted {shown}")),
        Err(error) => {
            let nothing = format!("What {shown} changes is already undone.");
            Err(stopped(git, change, error, Doing::Revert, nothing)?)
        }
    }
}

/// Why one of the two above stopped. At conflicts the page of changes takes over. With nothing
/// to change it is given up, and `nothing` said.
fn stopped(
    git: &Git,
    change: &Change<'_>,
    error: io::Error,
    what: Doing,
    nothing: String,
) -> Result<Refused, Refused> {
    if steps::is_stuck(git)? {
        return Ok(Refused::Conflicts);
    }
    if doing(&git.repository) != Some(what) {
        // git gives up a revert without any change by itself.
        let said = error.to_string();
        let is_empty = [
            "nothing to commit",
            "nothing added to commit",
            "no changes added",
        ]
        .iter()
        .any(|words| said.contains(words));
        return Ok(if is_empty {
            Refused::because(nothing)
        } else {
            error.into()
        });
    }
    if has_staged(git)? {
        // A hook said no, or nobody is known to commit as. It can be continued after.
        return Ok(error.into());
    }
    steps::abort(git, change)?;
    Ok(Refused::because(nothing))
}
