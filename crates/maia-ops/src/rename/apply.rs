//! Gives files new names, also names they take from each other.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use maia_base::names;
use maia_base::work::lock;

use crate::job::Work;
use crate::landing;
use crate::place::{Place, folded, valid};

/// Those from `start` on that wait for each other, as each wants the name of the one that `next_of`
/// says, and whether the last wants that of the first. None that were `looked_at` before.
fn line_from(
    start: usize,
    mut next_of: impl FnMut(usize) -> Option<usize>,
    looked_at: &mut [bool],
) -> (Vec<usize>, bool) {
    let mut line = Vec::new();
    let mut next = Some(start);
    while let Some(index) = next {
        let Some(looked_at) = looked_at.get_mut(index) else {
            break;
        };
        if std::mem::replace(looked_at, true) {
            let circle = index == start && !line.is_empty();
            return (line, circle);
        }
        line.push(index);
        // One that wants its own name has nothing to do, which `one` sees.
        next = next_of(index).filter(|&next| next != index);
    }
    (line, false)
}

/// Gives each path of `plan` its new name, and gives back from what to what those went that got
/// it. The others keep theirs, and why is said.
///
/// Nothing is written over. A name that another file of the plan is about to give up is waited
/// for; when names go round in a circle, one file waits under a hidden name for its own.
///
/// What is in a folder that should have got its name before, and did not, is left alone: at that
/// path there may be another folder.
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
    let next = |target: &PathBuf| by_source.get(target.as_path()).copied();
    let nexts: Vec<Option<usize>> = targets.iter().map(next).collect();
    let alike = |path: &Path| Some((path.parent()?.to_owned(), folded(path.file_name()?)));
    let sources = plan.iter().enumerate();
    let by_alike: HashMap<_, usize> = sources
        .filter_map(|(index, (from, _))| Some((alike(from)?, index)))
        .collect();
    let mut wanted: HashSet<usize> = nexts.iter().copied().flatten().collect();
    // On some disks "B" is the name of "b", on others that of another file: the disk is asked. Not
    // before it is the turn of a name, as the folder may get its own name first.
    let mut next_alike = |index: usize| {
        let target = targets.get(index)?;
        let other = *by_alike.get(&alike(target)?)?;
        let (source, _) = plan.get(other)?;
        let source = Place::new(source).ok()?;
        let is_one = other != index && is_one_file(&source, &source.beside(target.file_name()?));
        (is_one && wanted.insert(other)).then_some(other)
    };
    let mut next_of = |index: usize| {
        let next = nexts.get(index).copied().flatten();
        next.or_else(|| next_alike(index))
    };
    let mut looked_at = vec![false; plan.len()];
    let mut done = vec![false; plan.len()];
    let mut missed: HashSet<&Path> = HashSet::new();
    for start in 0..plan.len() {
        let (line, circle) = line_from(start, &mut next_of, &mut looked_at);
        let first = line.first().and_then(|&first| plan.get(first));
        // Those of a line are all in one folder.
        let is_astray =
            first.is_some_and(|(from, _)| from.ancestors().skip(1).any(|it| missed.contains(it)));
        let mut aside = None;
        if circle
            && !is_astray
            && let Some((from, _)) = first
        {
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
                None if is_astray => Err(io::Error::other("the folder it is in kept its name")),
                None => one(from, name),
                Some((from, hidden)) => from_aside(&hidden, &from, name),
            };
            match renamed {
                Ok(()) => {
                    if let Some(done) = done.get_mut(index) {
                        *done = from != to;
                    }
                }
                Err(error) => {
                    missed.insert(to);
                    work.state.problem(from, &said(&error, name));
                }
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
    let given = hidden.move_to(&from.beside(name));
    given.map_err(|error| landing::back(hidden, from, said(&error, name)))
}

fn one(from: &Path, name: &OsString) -> io::Result<()> {
    valid(name)?;
    let from = Place::new(from)?;
    if from.name() == name {
        return Ok(());
    }
    let to = from.beside(name);
    match from.move_to(&to) {
        // On a disk where "A" and "a" are one name, the name is taken by the file itself. Which
        // letters it takes for one only the disk knows. Nothing is written over either way.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && is_one_file(&from, &to) => {
            let hidden = from.part_for(name);
            from.move_to(&hidden)?;
            from_aside(&hidden, &from, name)
        }
        other => other,
    }
}

/// Whether both names lead to one file that has a single name.
pub(super) fn is_one_file(a: &Place, b: &Place) -> bool {
    let (Ok(a), Ok(b)) = (a.look(), b.look()) else {
        return false;
    };
    a.id == b.id && (a.is_folder() || a.links == 1)
}

fn said(error: &io::Error, name: &OsStr) -> io::Error {
    if error.kind() == io::ErrorKind::AlreadyExists {
        let text = format!("“{}” is already there", names::shown(name));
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
            let refused = refused.unwrap_err().to_string();
            assert!(refused.contains("“b” is already there"), "{refused}");
            assert_eq!(f.read(back), "waited");
            assert!(!f.path(".hidden").exists());
        }
        assert_eq!(f.read("b"), "somebody was faster");
    }
}
