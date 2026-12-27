//! Sending and getting work: fetch, pull and push for the branch HEAD is on, and merging
//! another branch into it. git does the work and never asks for anything at a terminal; what it
//! says is put in plain words.

use maia_base::say;

use super::refused::Replace;
use super::steps::{Doing, doing, is_stuck};
use super::undo::keeps_untracked;
use super::{COMMITTING, NETWORK, Refused};
use crate::git::{Change, Git, Hooks, said};
use crate::words::{explain, merge_refusal};

/// How a pull joins the two sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pull {
    /// Only when this side has nothing of its own; refused as [`Refused::Diverged`] otherwise.
    ForwardOnly,
    /// With a merge commit.
    Merge,
    /// By making this side's commits again on top of the other's.
    Rebase,
}

fn commits(count: usize) -> String {
    say::count(count, "commit", "commits")
}

/// The branch HEAD is on.
fn branch(git: &Git, to_do: &str) -> Result<String, Refused> {
    let none = || {
        Refused::because(format!(
            "HEAD isn't on a branch, so there is nothing to {to_do}"
        ))
    };
    git.branch()?.ok_or_else(none)
}

/// The branch it follows: "origin/main".
fn upstream(git: &Git) -> std::io::Result<Option<String>> {
    git.line([
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{upstream}",
    ])
}

/// Commits HEAD has that its upstream lacks, and the other way round.
fn counts(git: &Git) -> std::io::Result<Option<(usize, usize)>> {
    let told = git.line(["rev-list", "--left-right", "--count", "HEAD...@{upstream}"])?;
    let mut numbers = told.iter().flat_map(|told| told.split_whitespace());
    let mut next = || numbers.next()?.parse().ok();
    Ok(next().zip(next()))
}

/// Runs a step that uses the network.
fn over_network(change: &Change<'_>, args: &[&str]) -> std::io::Result<String> {
    let tool = change.tool(Hooks::On)?.timeout(NETWORK).args(args);
    said(&tool.run()?)
}

fn explained(error: &std::io::Error) -> Refused {
    Refused::because(explain(&say::error(error)))
}

pub(super) fn fetch(git: &Git, change: &Change<'_>) -> Result<String, Refused> {
    if git.settings.remotes().is_empty() {
        return Err(Refused::because(
            "This repository has no remote to fetch from.",
        ));
    }
    over_network(change, &["fetch", "--all", "--prune", "--quiet"]).map_err(|e| explained(&e))?;
    Ok(match counts(git)? {
        Some((_, 0)) => "Fetched: up to date".into(),
        Some((_, behind)) => format!("Fetched: {} to pull", commits(behind)),
        None => "Fetched".into(),
    })
}

pub(super) fn pull(git: &Git, change: &Change<'_>, how: Pull) -> Result<String, Refused> {
    let into = branch(git, "pull into.")?;
    let from = upstream(git)?.ok_or_else(|| {
        Refused::because(format!(
            "{into} doesn't track a remote branch yet. Push publishes it."
        ))
    })?;
    let before = git.commit("HEAD")?;
    // What is new comes first, to see what it would be written over. git doesn't look.
    over_network(change, &["fetch", "--quiet"]).map_err(|e| explained(&e))?;
    match (how, &before, git.commit("@{upstream}")?) {
        // It starts anew from the other side.
        (Pull::Rebase, Some(here), Some(there)) => {
            keeps_untracked(git, "The pull", here, &there)?;
        }
        _ => joins_untracked(git, "The pull", "@{upstream}")?,
    }
    let args: &[&str] = match how {
        Pull::Merge => &["merge", "--no-edit", "--quiet", "@{upstream}"],
        // The branch it follows is meant, and commits that were taken back there stay away.
        Pull::Rebase if before.is_some() => &["rebase", "--quiet"],
        Pull::Rebase | Pull::ForwardOnly => &["merge", "--ff-only", "--quiet", "@{upstream}"],
    };
    if let Err(error) = over_network(change, args) {
        if is_stuck(git)? {
            return Err(Refused::Conflicts);
        }
        let complaint = error.to_string();
        let lower = complaint.to_lowercase();
        if how == Pull::ForwardOnly
            && (lower.contains("not possible to fast-forward") || lower.contains("diverg"))
        {
            return Err(Refused::Diverged);
        }
        return Err(Refused::because(merge_refusal(&complaint, &from, &into)));
    }
    let after = git.commit("HEAD")?;
    if before == after {
        return Ok("Already up to date".into());
    }
    let count = match (&before, &after) {
        (Some(before), Some(after)) => {
            git.line(["rev-list", "--count", &format!("{before}..{after}")])?
        }
        _ => None,
    };
    let count = count.and_then(|count| count.parse().ok());
    Ok(match (how, count) {
        (Pull::Merge, _) => format!("Merged {from}"),
        (Pull::Rebase, _) => format!("Rebased onto {from}"),
        (Pull::ForwardOnly, Some(count)) => format!("Pulled {}", commits(count)),
        (Pull::ForwardOnly, None) => "Pulled".into(),
    })
}

/// The remote a new branch goes to: `origin` when there is one, else the only one.
fn remote_for_new(git: &Git) -> Result<String, Refused> {
    let remotes = git.settings.remotes();
    match remotes.as_slice() {
        [] => Err(Refused::because(
            "This repository has no remote to send it to.",
        )),
        [only] => Ok(only.clone()),
        several if several.iter().any(|name| name == "origin") => Ok("origin".into()),
        _ => Err(Refused::because(
            "There are several remotes and none is called origin: publish this branch from a \
             terminal.",
        )),
    }
}

/// Pushes the branch HEAD is on, or publishes one that has no upstream yet. With `replace`, the
/// remote's branch is replaced if it is still what the person saw.
pub(super) fn push(
    git: &Git,
    change: &Change<'_>,
    replace: Option<&Replace>,
) -> Result<String, Refused> {
    let name = branch(git, "push.")?;
    let Some(upstream) = upstream(git)? else {
        let remote = remote_for_new(git)?;
        if remote.starts_with('-') {
            return Err(Refused::because("That remote's name can't be used."));
        }
        over_network(change, &["push", "--quiet", "-u", &remote, "HEAD"])
            .map_err(|e| explained(&e))?;
        return Ok(format!("Published {name} to {remote}"));
    };
    let ahead = counts(git)?.map(|(ahead, _)| ahead);
    if let Some(replace) = replace {
        return push_over(change, &name, &upstream, replace);
    }
    if let Err(error) = over_network(change, &["push", "--quiet"]) {
        let lower = error.to_string().to_lowercase();
        let behind = lower.contains("fetch first") || lower.contains("non-fast-forward");
        let there = git.commit("@{upstream}")?;
        let merged = git.settings.value(&format!("branch.{name}.merge"));
        let merged = merged.and_then(|merged| merged.strip_prefix("refs/heads/"));
        return Err(
            match (behind && lower.contains("rejected"), there, merged) {
                (true, Some(at), Some(branch)) => Refused::Behind(Replace {
                    branch: branch.to_owned(),
                    upstream,
                    at,
                }),
                _ => explained(&error),
            },
        );
    }
    Ok(match ahead {
        Some(0) => "Nothing to push".into(),
        Some(ahead) => format!("Pushed {} to {upstream}", commits(ahead)),
        None => format!("Pushed to {upstream}"),
    })
}

/// Puts the branch `name` in the place of `upstream` when that is still what the person saw.
fn push_over(
    change: &Change<'_>,
    name: &str,
    upstream: &str,
    replace: &Replace,
) -> Result<String, Refused> {
    if replace.upstream != upstream {
        return Err(Refused::because(format!(
            "{name} follows {upstream} now. Look again before replacing it."
        )));
    }
    let lease = format!("--force-with-lease={}:{}", replace.branch, replace.at);
    match over_network(change, &["push", "--quiet", &lease]) {
        Ok(_) => Ok(format!("Pushed, replacing {upstream}")),
        Err(error) if error.to_string().contains("stale info") => Err(Refused::because(format!(
            "{upstream} changed since it was last fetched, so it wasn't replaced. Fetch \
                 and look first."
        ))),
        Err(error) => Err(explained(&error)),
    }
}

/// Refuses `deed`, which joins `what` with HEAD, when what came there since the two parted would be
/// written over a file that git doesn't track.
fn joins_untracked(git: &Git, deed: &str, what: &str) -> Result<(), Refused> {
    let parted = match git.commit("HEAD")? {
        Some(here) => git.line(["merge-base", &here, what])?,
        None => Some(git.empty_tree()?),
    };
    let there = git.commit(what)?;
    // Without a common commit git refuses by itself.
    match parted.zip(there) {
        Some((parted, there)) => keeps_untracked(git, deed, &parted, &there),
        None => Ok(()),
    }
}

/// Merges `what`, a branch of either kind, into the one HEAD is on: a fast-forward when git
/// can, unless the person's `merge.ff` says otherwise, else a merge commit with git's message.
/// What is said names the commit it was at, which a reset can go back to.
pub(super) fn merge(git: &Git, change: &Change<'_>, what: &str) -> Result<String, Refused> {
    let into = git.branch()?.unwrap_or_else(|| "HEAD".into());
    if let Some(doing) = doing(&git.repository) {
        return Err(Refused::because(format!(
            "{} is still in progress: continue or abort it on the Changes page first.",
            doing.label()
        )));
    }
    let before = git.commit("HEAD")?;
    let before = before.ok_or_else(|| Refused::because("There is no commit to merge into yet."))?;
    joins_untracked(git, "The merge", what)?;
    let tool = change.tool(Hooks::On)?.timeout(COMMITTING);
    let merged = said(&tool.args(["merge", "--no-edit", "--quiet", what]).run()?);
    if let Err(error) = merged {
        if doing(&git.repository) == Some(Doing::Merge) && git.has_conflicts()? {
            return Err(Refused::Conflicts);
        }
        let why = merge_refusal(&error.to_string(), what, &into);
        return Err(Refused::because(why));
    }
    let after = git.commit("HEAD")?.unwrap_or_default();
    let was = super::short(&before);
    Ok(if after == before {
        format!("{into} already has everything on {what}")
    } else if Some(&after) == git.commit(what)?.as_ref() {
        format!("Fast-forwarded {into} to {what} \u{b7} it was at {was}")
    } else {
        format!("Merged {what} into {into} \u{b7} it was at {was}")
    })
}
