//! Giving up changes, in a way that they can be found again: discarding, resetting, the stash.

use maia_base::words::THE_BIN;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::index::{FROM_INPUT, list};
use super::{Refused, Trash, last_part, named, short};
use crate::branches::Stash;
use crate::changed::{Change as What, ChangedFile, path};
use crate::git::{Change, Git, Hooks, said, settled};
use crate::words::name_some;

/// The unstaged changes to one file, as the person saw them listed when they said that they
/// can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discard {
    file: ChangedFile,
}

impl Discard {
    /// For a file from the list of what is not staged. `None` for one in conflict: that is
    /// settled, or what brought it is given up.
    pub fn of(file: &ChangedFile) -> Option<Self> {
        (file.change != What::Conflict).then(|| Self { file: file.clone() })
    }

    /// Whether git doesn't know the file, so that it goes to the trash as a whole.
    pub fn is_untracked(&self) -> bool {
        self.file.change == What::Untracked
    }

    /// The question to ask first: what goes, and where to.
    pub fn question(&self) -> String {
        let name = self.file.shown();
        let name = name.trim_end_matches('/');
        if self.is_untracked() {
            format!("Move {name} to {THE_BIN}?")
        } else {
            format!("Discard the changes to {name}? They are kept in the stash.")
        }
    }
}

/// What the stash is on now.
fn newest_stash(git: &Git) -> io::Result<Option<String>> {
    git.commit("refs/stash")
}

pub(super) fn to_trash(git: &Git, discard: &Discard, trash: Trash<'_>) -> Result<String, Refused> {
    let path = &discard.file.path;
    // It may have been added since, and then the list that was seen is out of date.
    let known = git.read()?.args(["ls-files", "-z", "--"]).arg(path);
    if !settled(known.run()?)?.is_empty() {
        return Err(Refused::because("git knows that file by now. Look again."));
    }
    let bare = path.as_os_str().as_bytes();
    let bare = self::path(bare.strip_suffix(b"/").unwrap_or(bare));
    trash(&git.file(&bare)?)?;
    Ok(format!("Moved {} to {THE_BIN}", last_part(&bare)))
}

pub(super) fn to_stash(
    git: &Git,
    change: &Change<'_>,
    discard: &Discard,
) -> Result<String, Refused> {
    let file = &discard.file;
    git.file(&file.path)?;
    let mut paths = vec![file.path.clone()];
    paths.extend(file.from.clone());
    let message = format!("Discarded in Maia: {}", file.shown());
    let before = newest_stash(git)?;
    let tool = change
        .tool(Hooks::Off)?
        .args(["stash", "push", "-q", "--keep-index", "-m", &message])
        .args(FROM_INPUT)
        .input(list(&paths));
    said(&tool.run()?)?;
    if newest_stash(git)? == before {
        return Err(Refused::because(
            "There was nothing to discard. Look again.",
        ));
    }
    Ok(format!(
        "Discarded the changes to {} \u{b7} kept in the stash",
        last_part(&file.path)
    ))
}

pub(super) fn reset_branch(git: &Git, change: &Change<'_>, to: &str) -> Result<String, Refused> {
    let (branch, old) = here(git)?;
    change.run(["reset", "-q", "--mixed", named(to)?])?;
    Ok(format!(
        "Reset {branch} to {} \u{b7} it was at {}",
        short(to),
        short(&old)
    ))
}

pub(super) fn reset_files(git: &Git, change: &Change<'_>, to: &str) -> Result<String, Refused> {
    let (branch, old) = here(git)?;
    let target = git.commit(named(to)?)?;
    let target = target.ok_or_else(|| Refused::because(format!("git doesn't know {to}")))?;
    if git.has_conflicts()? {
        return Err(Refused::because(
            "Some files are in conflict, which the stash can't keep. Settle them, or abort what \
             is in progress.",
        ));
    }
    keeps_untracked(git, "The reset", &old, &target)?;
    let before = newest_stash(git)?;
    let message = format!("Before resetting {branch} in Maia");
    change.run(["stash", "push", "-q", "-m", &message])?;
    let is_kept = newest_stash(git)? != before;
    change.run(["reset", "-q", "--hard", &target])?;
    let kept = if is_kept {
        ", your changes kept in the stash"
    } else {
        ""
    };
    Ok(format!(
        "Reset {branch} to {} \u{b7} it was at {}{kept}",
        short(to),
        short(&old)
    ))
}

/// The branch HEAD is on and its commit.
fn here(git: &Git) -> Result<(String, String), Refused> {
    let branch = git.branch()?.unwrap_or_else(|| "HEAD".into());
    let at = git.commit("HEAD")?;
    let at = at.ok_or_else(|| Refused::because("There is no commit yet."))?;
    Ok((branch, at))
}

/// Refuses `what`, which brings the changes between two commits into the files, when it would
/// write over something git doesn't track. A reset does so without a word, and so does everything
/// else where the file is an ignored one.
pub(super) fn keeps_untracked(git: &Git, what: &str, from: &str, to: &str) -> Result<(), Refused> {
    let lost = in_the_way(git, from, to)?;
    if lost.is_empty() {
        return Ok(());
    }
    let lost: Vec<&str> = lost.iter().map(String::as_str).collect();
    Err(Refused::because(format!(
        "{what} would overwrite {}, which git doesn't track. Move them away or commit them first.",
        name_some(&lost)
    )))
}

/// Files git doesn't track that the changes from one commit to another would be written over.
/// They are in no stash.
fn in_the_way(git: &Git, from: &str, to: &str) -> io::Result<Vec<String>> {
    // What only changes there can be gone from the branch here, so more than the new ones count.
    let args = ["diff-tree", "-r", "-z", "--no-renames", "--name-only"];
    let coming = git.ask(args.into_iter().chain(["--diff-filter=d", from, to]))?;
    let coming: Vec<PathBuf> = coming
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
        .filter_map(|name| occupied(git, &path(name)))
        .collect();
    if coming.is_empty() {
        return Ok(Vec::new());
    }
    let known = git.ask(["ls-files", "-z"])?;
    let known: HashSet<&[u8]> = known.split(|&byte| byte == 0).collect();
    let mut lost = Vec::new();
    for place in coming {
        if known.contains(place.as_os_str().as_bytes()) {
            continue;
        }
        if git.file(&place)?.is_dir() {
            let within = git.read()?.args(["ls-files", "--others", "-z", "--"]);
            if settled(within.arg(&place).run()?)?.is_empty() {
                continue;
            }
        }
        let shown = place.to_string_lossy().into_owned();
        if !lost.contains(&shown) {
            lost.push(shown);
        }
    }
    Ok(lost)
}

/// What is on the disk where `path` is to be written: something there, or a file where one of
/// its folders is to be.
fn occupied(git: &Git, path: &Path) -> Option<PathBuf> {
    let root = git.repository.root();
    if fs::symlink_metadata(root.join(path)).is_ok() {
        return Some(path.to_owned());
    }
    let mut above = path
        .ancestors()
        .skip(1)
        .filter(|a| !a.as_os_str().is_empty());
    let there =
        above.find_map(|folder| Some((folder, fs::symlink_metadata(root.join(folder)).ok()?)));
    there
        .filter(|(_, about)| !about.is_dir())
        .map(|(folder, _)| folder.to_owned())
}

/// Applies, pops or drops a stash, after making sure that it still is the one that was listed.
pub(super) fn stash(
    git: &Git,
    change: &Change<'_>,
    stash: &Stash,
    verb: &str,
) -> Result<String, Refused> {
    let name = named(&stash.name)?;
    if git.commit(name)?.as_ref() != Some(&stash.hash) {
        return Err(Refused::because(
            "The stash list has changed. Open the menu again.",
        ));
    }
    if verb != "drop" {
        keeps_untracked(git, "The stash", &format!("{}^", stash.hash), &stash.hash)?;
    }
    match change.run(["stash", verb, "-q", name]) {
        Ok(_) => {}
        // git leaves the conflicts in the files, and keeps the stash.
        Err(_) if verb != "drop" && git.has_conflicts()? => return Err(Refused::Conflicts),
        Err(error) => return Err(error.into()),
    }
    Ok(match verb {
        "apply" => format!("Applied {name}"),
        "pop" => format!("Applied and dropped {name}"),
        _ => format!("Dropped {name} \u{b7} it was {}", short(&stash.hash)),
    })
}
