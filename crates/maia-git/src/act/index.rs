//! Into the index and out of it: files, hunks, lines.

use std::collections::HashSet;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use maia_base::say;

use super::conflicts::has_markers;
use super::{Refused, last_part};
use crate::changed::path;
use crate::diff::{Direction, Patch};
use crate::git::{Change, Git, Hooks, said};
use crate::words::name_some;

/// Paths as git reads them from its input. Thousands would not fit on a command line.
pub(super) fn list(paths: &[PathBuf]) -> Vec<u8> {
    let mut all = Vec::new();
    for path in paths {
        all.extend_from_slice(path.as_os_str().as_bytes());
        all.push(0);
    }
    all
}

/// The options that go with [`list`].
pub(super) const FROM_INPUT: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];

/// Paths are names of files below the top, as the lists have them. Anything else could mean
/// more than what was looked at.
fn check_paths(git: &Git, paths: &[PathBuf]) -> io::Result<()> {
    paths.iter().try_for_each(|path| git.file(path).map(drop))
}

fn on_paths(change: &Change<'_>, args: &[&str], paths: &[PathBuf]) -> io::Result<String> {
    let tool = change.tool(Hooks::Off)?.args(args).args(FROM_INPUT);
    said(&tool.input(list(paths)).run()?)
}

fn what(paths: &[PathBuf]) -> String {
    match paths {
        [one] => last_part(one),
        several => say::count(several.len(), "file", "files"),
    }
}

/// The files that git still has in conflict.
fn in_conflict(git: &Git) -> io::Result<HashSet<PathBuf>> {
    let listed = git.ask(["ls-files", "-u", "-z"])?;
    let entries = listed.split(|&byte| byte == 0);
    let paths = entries.filter_map(|entry| {
        let (_, name) = crate::guard::split_at(entry, memchr::memchr(b'\t', entry))?;
        Some(path(name))
    });
    Ok(paths.collect())
}

/// Files in conflict that are staged with their markers in would be committed like that.
fn check_settled(git: &Git, is_meant: impl Fn(&Path) -> bool) -> Result<(), Refused> {
    let mut open: Vec<String> = in_conflict(git)?
        .iter()
        .filter(|path| is_meant(path) && has_markers(&git.repository, path))
        .map(|path| last_part(path))
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    open.sort_unstable();
    let names: Vec<&str> = open.iter().map(String::as_str).collect();
    let verb = if names.len() == 1 { "has" } else { "have" };
    Err(Refused::because(format!(
        "{} still {verb} conflict markers: settle them first.",
        name_some(&names)
    )))
}

pub(super) fn stage(git: &Git, change: &Change<'_>, paths: &[PathBuf]) -> Result<String, Refused> {
    check_paths(git, paths)?;
    check_settled(git, |path| {
        paths.iter().any(|staged| path.starts_with(staged))
    })?;
    on_paths(change, &["add", "-A"], paths)?;
    Ok(format!("Staged {}", what(paths)))
}

pub(super) fn stage_all(git: &Git, change: &Change<'_>) -> Result<String, Refused> {
    check_settled(git, |_| true)?;
    change.run(["add", "-A"])?;
    Ok("Staged every change".into())
}

pub(super) fn unstage(
    git: &Git,
    change: &Change<'_>,
    paths: &[PathBuf],
) -> Result<String, Refused> {
    check_paths(git, paths)?;
    // Before the first commit there is nothing to go back to.
    if git.commit("HEAD")?.is_some() {
        on_paths(change, &["restore", "-q", "--staged"], paths)?;
    } else {
        on_paths(change, &["rm", "-q", "-r", "-f", "--cached"], paths)?;
    }
    Ok(format!("Unstaged {}", what(paths)))
}

pub(super) fn unstage_all(git: &Git, change: &Change<'_>) -> Result<String, Refused> {
    if super::doing(&git.repository).is_some() {
        // Resetting the index would also end the merge, and with it which commits it joins.
        change.run(["restore", "-q", "--staged", "--", "."])?;
    } else if git.commit("HEAD")?.is_some() {
        change.run(["reset", "-q"])?;
    } else {
        change.run(["rm", "-q", "-r", "-f", "--cached", "--", "."])?;
    }
    Ok("Unstaged everything".into())
}

pub(super) fn apply(change: &Change<'_>, patch: &Patch) -> Result<String, Refused> {
    let tool = change
        .tool(Hooks::Off)?
        .args(["apply", "--cached", "--whitespace=nowarn"]);
    let (tool, verb) = match patch.direction {
        Direction::Stage => (tool, "Staged"),
        Direction::Unstage => (tool.arg("-R"), "Unstaged"),
    };
    said(&tool.arg("-").input(patch.bytes.clone()).run()?)?;
    Ok(match patch.lines {
        Some(lines) => format!("{verb} {}", say::count(lines, "line", "lines")),
        None => format!("{verb} the hunk"),
    })
}
