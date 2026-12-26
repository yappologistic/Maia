//! Gives files new names, also names they take from each other.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use maia_base::work::lock;

use crate::job::Work;
use crate::landing;
use crate::place::{Place, valid};

/// Gives each path of `plan` its new name, and gives back from what to what those went that got
/// it. The others keep theirs, and why is said.
///
/// Nothing is written over. A name that another file of the plan is about to give up is waited
/// for; when names go round in a circle, one file waits under a hidden name for its own.
pub(crate) fn run(work: &Work<'_>, plan: &[(PathBuf, OsString)]) -> Vec<(PathBuf, PathBuf)> {
    let targets: Vec<PathBuf> = plan
        .iter()
        .map(|(from, name)| from.with_file_name(name))
        .collect();
    let by_source: HashMap<&Path, usize> = plan
        .iter()
        .enumerate()
        .map(|(index, (from, _))| (from.as_path(), index))
        .collect();
    let mut looked_at = vec![false; plan.len()];
    let mut done = vec![false; plan.len()];
    for start in 0..plan.len() {
        // Those that wait for each other: each wants the name of the next.
        let mut line = Vec::new();
        let mut next = Some(start);
        let mut circle = false;
        while let Some(index) = next {
            let Some(looked_at) = looked_at.get_mut(index) else {
                break;
            };
            if std::mem::replace(looked_at, true) {
                // Back at the first of this line, or at one that was dealt with before.
                circle = index == start && !line.is_empty();
                break;
            }
            line.push(index);
            let target = targets.get(index).map(PathBuf::as_path);
            next = target.and_then(|target| by_source.get(target).copied());
            if next == Some(index) {
                // Its own name: nothing to do, which `one` sees.
                next = None;
            }
        }
        let mut aside = None;
        if circle && let Some((from, _)) = line.first().and_then(|&first| plan.get(first)) {
            let moved = Place::new(from).and_then(|from| {
                let hidden = from.part_for(from.name());
                from.move_to(&hidden).map(|()| (from, hidden))
            });
            match moved {
                Ok(moved) => aside = Some(moved),
                Err(error) => work.state.problem(from, &error),
            }
        }
        for &index in line.iter().rev() {
            let (Some((from, name)), Some(to)) = (plan.get(index), targets.get(index)) else {
                continue;
            };
            let renamed = match aside.take_if(|_| line.first() == Some(&index)) {
                None => one(from, name),
                Some((from, hidden)) => from_aside(&hidden, &from, name),
            };
            match renamed {
                Ok(()) => {
                    if let Some(done) = done.get_mut(index) {
                        *done = from != to;
                    }
                }
                Err(error) => work.state.problem(from, &said(&error, name)),
            }
            work.state.item_done();
        }
    }
    let all = plan.iter().zip(targets).zip(done);
    let pairs = all.filter(|(_, done)| *done);
    let pairs: Vec<_> = pairs
        .map(|(((from, _), to), _)| (from.clone(), to))
        .collect();
    lock(&work.state.ledger).pairs.extend(pairs.iter().cloned());
    pairs
}

/// Gives the file that waited at `hidden` its new name.
fn from_aside(hidden: &Place, from: &Place, name: &OsStr) -> io::Result<()> {
    hidden.move_to(&from.beside(name)).inspect_err(|_| {
        // Back to its old name, or beside whoever has that by now.
        let _ = landing::beside(hidden, from, from.name());
    })
}

fn one(from: &Path, name: &OsString) -> io::Result<()> {
    valid(name)?;
    let from = Place::new(from)?;
    if from.name() == name {
        return Ok(());
    }
    let to = from.beside(name);
    match from.move_to(&to) {
        // On a disk where "A" and "a" are one name, the name is taken by the file itself.
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && from.name().eq_ignore_ascii_case(name)
                && is_one_file(&from, &to) =>
        {
            let hidden = from.part_for(name);
            from.move_to(&hidden)?;
            hidden.move_to(&to).inspect_err(|_| {
                let _ = hidden.move_to(&from);
            })
        }
        other => other,
    }
}

/// Whether both names lead to one file that has a single name.
fn is_one_file(a: &Place, b: &Place) -> bool {
    let (Ok(a), Ok(b)) = (a.stat(), b.stat()) else {
        return false;
    };
    let folder = rustix::fs::FileType::from_raw_mode(a.st_mode).is_dir();
    (a.st_dev, a.st_ino) == (b.st_dev, b.st_ino) && (folder || a.st_nlink == 1)
}

fn said(error: &io::Error, name: &OsString) -> io::Error {
    if error.kind() == io::ErrorKind::AlreadyExists {
        let text = format!("“{}” is already there", name.to_string_lossy());
        return io::Error::new(io::ErrorKind::AlreadyExists, text);
    }
    crate::job::outcome::worded(error, maia_base::say::error(error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    #[test]
    fn one_that_waited_in_vain_is_not_left_hidden() {
        let f = Fixture::new("aside");
        f.write("b", "somebody was faster");
        for back in ["a", "a (1)"] {
            f.write(".hidden", "waited");
            let refused = from_aside(&f.place(".hidden"), &f.place("a"), OsStr::new("b"));
            assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(f.read(back), "waited");
            assert!(!f.path(".hidden").exists());
        }
        assert_eq!(f.read("b"), "somebody was faster");
    }
}
