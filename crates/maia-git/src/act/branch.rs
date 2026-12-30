//! Branches and tags: switching, making, naming and deleting them.

use std::io;

use super::refused::UnmergedBranch;
use super::{Refused, named, short};
use crate::git::{Change, Git, Hooks, said};

/// Switching runs the hook for it, as it does at a terminal. Unlike there, a file that is ignored
/// is not written over without a word: it is often the only copy of somebody's keys.
fn switching(change: &Change<'_>, args: &[&str]) -> io::Result<String> {
    let tool = change
        .tool(Hooks::On)?
        .args(["switch", "-q", "--no-overwrite-ignore"])
        .args(args);
    said(&tool.run()?)
}

/// What a new name is for.
#[derive(Clone, Copy)]
enum For {
    Branch,
    Tag,
}

/// A name that git takes for a new branch or tag, without the spaces around it.
fn new_name<'a>(git: &Git, name: &'a str, what: For) -> Result<&'a str, Refused> {
    let (what, folder) = match what {
        For::Branch => ("branch", "heads"),
        For::Tag => ("tag", "tags"),
    };
    let name = name.trim();
    if name.is_empty() {
        return Err(Refused::because(format!("A {what} needs a name")));
    }
    let full = format!("refs/{folder}/{name}");
    let fits = !name.starts_with('-')
        // git takes this one for HEAD itself in many places.
        && name != "HEAD"
        && git.read()?.args(["check-ref-format", &full]).run()?.ok();
    if fits {
        Ok(name)
    } else {
        Err(Refused::because(format!("{name:?} can't be a {what} name")))
    }
}

pub(super) fn switch(change: &Change<'_>, name: &str) -> Result<String, Refused> {
    switching(change, &["--no-guess", named(name)?])?;
    Ok(format!("Switched to {name}"))
}

pub(super) fn track(git: &Git, change: &Change<'_>, name: &str) -> Result<String, Refused> {
    // The name of a remote may have a slash in it, and be the start of another's.
    let remotes = git.settings.remotes();
    let on = |remote: &String| name.strip_prefix(remote.as_str())?.strip_prefix('/');
    let branch = remotes.iter().filter_map(on).min_by_key(|name| name.len());
    let branch = branch.unwrap_or_else(|| name.split_once('/').map_or(name, |(_, it)| it));
    switching(change, &["--track", "-c", named(branch)?, named(name)?])?;
    Ok(format!("Switched to {branch}"))
}

/// git refuses by itself when a change in the files would be overwritten, and says which.
pub(super) fn checkout(change: &Change<'_>, at: &str) -> Result<String, Refused> {
    switching(change, &["--detach", named(at)?])?;
    Ok(format!("Checked out {}, on no branch", short(at)))
}

/// Makes a branch at `at`, or at HEAD.
pub(super) fn create(
    git: &Git,
    change: &Change<'_>,
    name: &str,
    at: Option<&str>,
    switch: bool,
) -> Result<String, Refused> {
    let name = new_name(git, name, For::Branch)?;
    let at = at.map(named).transpose()?;
    let place = at
        .map(|at| format!(" at {}", short(at)))
        .unwrap_or_default();
    if switch {
        let args = [Some("--no-track"), Some("-c"), Some(name), at];
        let args: Vec<&str> = args.into_iter().flatten().collect();
        switching(change, &args)?;
        return Ok(match at {
            Some(_) => format!("Created {name}{place} and switched to it"),
            None => format!("Created and switched to {name}"),
        });
    }
    change.run(["branch", "--no-track", name].into_iter().chain(at))?;
    Ok(format!("Created {name}{place}"))
}

pub(super) fn rename(
    git: &Git,
    change: &Change<'_>,
    from: &str,
    to: &str,
) -> Result<String, Refused> {
    let to = new_name(git, to, For::Branch)?;
    change.run(["branch", "-m", named(from)?, to])?;
    Ok(format!("Renamed {from} to {to}"))
}

pub(super) fn delete(git: &Git, change: &Change<'_>, name: &str) -> Result<String, Refused> {
    let name = named(name)?;
    let at = git.commit(&format!("refs/heads/{name}"))?;
    let at = at.ok_or_else(|| Refused::because(format!("There is no branch {name}")))?;
    match change.run(["branch", "-d", name]) {
        Ok(_) => Ok(deleted(name, &at)),
        Err(error) if error.to_string().contains("not fully merged") => {
            let is_kept = is_on_another(git, name, &at)?;
            let name = name.to_owned();
            let seen = UnmergedBranch { name, at };
            if is_kept {
                return delete_unmerged(git, change, &seen);
            }
            Err(Refused::Unmerged(seen))
        }
        Err(error) => Err(error.into()),
    }
}

/// Whether the commit `at` of the branch `name` is on another branch too, here or as a remote
/// had it. git only looks at HEAD and what the branch follows.
fn is_on_another(git: &Git, name: &str, at: &str) -> Result<bool, Refused> {
    let holds = format!("--contains={at}");
    let own = format!("refs/heads/{name}");
    let all = git.ask([
        "for-each-ref",
        "--count=2",
        "--format=%(refname)",
        &holds,
        "refs/heads",
        "refs/remotes",
    ])?;
    let all = String::from_utf8_lossy(&all);
    Ok(all.lines().any(|other| other != own))
}

pub(super) fn delete_unmerged(
    git: &Git,
    change: &Change<'_>,
    seen: &UnmergedBranch,
) -> Result<String, Refused> {
    let UnmergedBranch { name, at } = seen;
    if git.commit(&format!("refs/heads/{name}"))?.as_ref() != Some(at) {
        return Err(Refused::because(format!(
            "{name} has moved on since. Look at it again before deleting it."
        )));
    }
    change.run(["branch", "-D", named(name)?])?;
    Ok(deleted(name, at))
}

fn deleted(name: &str, at: &str) -> String {
    format!("Deleted {name} \u{b7} it was at {}", short(at))
}

pub(super) fn tag(
    git: &Git,
    change: &Change<'_>,
    name: &str,
    at: &str,
    message: &str,
) -> Result<String, Refused> {
    let (name, at, message) = (new_name(git, name, For::Tag)?, named(at)?, message.trim());
    if message.is_empty() {
        change.run(["tag", name, at])?;
    } else {
        let tool = change.tool(Hooks::Off)?.input(message);
        let args = ["tag", "-a", "--cleanup=whitespace", "-F", "-", name, at];
        said(&tool.args(args).run()?)?;
    }
    Ok(format!("Tagged {} as {name}", short(at)))
}

pub(super) fn delete_tag(change: &Change<'_>, name: &str) -> Result<String, Refused> {
    let said = change.run(["tag", "-d", named(name)?])?;
    // "Deleted tag 'v1' (was 1a2b3c4)": the way back, when it was one with a message.
    let was = said
        .rsplit_once("(was ")
        .and_then(|(_, rest)| rest.split(')').next());
    Ok(format!(
        "Deleted the tag {name} \u{b7} it was at {}",
        was.unwrap_or_default()
    ))
}
