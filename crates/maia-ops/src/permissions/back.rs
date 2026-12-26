//! Gives files the rights and owners back that a change took from them, or does the change again.

use std::io;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Gid, Uid, chownat, fstat};

use super::{held, set_mode};
use crate::job::state::State;
use crate::place::Place;

/// Mode, owner and group.
pub type Rights = [u32; 3];

/// Something whose rights changed, from what they were to what they became.
pub type Permitted = (PathBuf, Rights, Rights);

/// How many of them are written down. One change of more than that has no Undo: remembering it
/// would cost more than all other changes together.
pub(crate) const MOST_CHANGED: usize = 100_000;

/// Turns each from its later rights to its earlier ones, or with `again` the other way. What has
/// others by now is left alone. `changed` has folders before what is in them. Gives back those
/// that were turned.
pub(crate) fn turn(changed: &[Permitted], again: bool, state: &State) -> Vec<Permitted> {
    let sides = |(_, before, after): &Permitted| {
        if again {
            (*before, *after)
        } else {
            (*after, *before)
        }
    };
    // From the outside in, each gets what it had besides what it will have, so that what is in a
    // folder can be reached. From the inside out, it then loses what it should not have.
    let mut open = Vec::new();
    for one in changed {
        if state.stop() {
            break;
        }
        let (now, to) = sides(one);
        match widen(&one.0, now, to) {
            Ok(()) => open.push(one),
            Err(error) => {
                state.problem(&one.0, &error);
                state.item_done();
            }
        }
    }
    let mut done = Vec::new();
    for one in open.into_iter().rev() {
        match settle(&one.0, sides(one).1) {
            Ok(()) => done.push(one.clone()),
            Err(error) => state.problem(&one.0, &error),
        }
        state.item_done();
    }
    done.reverse();
    done
}

fn widen(path: &Path, now: Rights, to: Rights) -> io::Result<()> {
    let at = Place::new(path)?;
    let itself = held(at.folder(), at.name())?;
    let about = fstat(&itself)?;
    if [about.st_mode & 0o7777, about.st_uid, about.st_gid] != now {
        return Err(io::Error::other("its permissions changed since"));
    }
    if FileType::from_raw_mode(about.st_mode) != FileType::Directory {
        return Ok(());
    }
    set_mode(&itself, now[0] | to[0])
}

fn settle(path: &Path, [mode, owner, group]: Rights) -> io::Result<()> {
    let at = Place::new(path)?;
    let itself = held(at.folder(), at.name())?;
    let about = fstat(&itself)?;
    if [about.st_uid, about.st_gid] != [owner, group] {
        let (owner, group) = (Uid::from_raw(owner), Gid::from_raw(group));
        chownat(&itself, "", Some(owner), Some(group), AtFlags::EMPTY_PATH)?;
    }
    if FileType::from_raw_mode(about.st_mode) == FileType::Symlink {
        return Ok(());
    }
    set_mode(&itself, mode)
}
