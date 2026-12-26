//! Gives files the rights and owners back that a change took from them, or does the change again.

use std::io;
use std::path::Path;

use rustix::fs::FileType;

use super::{Held, set_mode};
use crate::job::state::State;
use crate::permissions::{Permitted, Rights};
use crate::place::Place;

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
    let itself = Held::of(at.folder(), at.name())?;
    let (kind, rights) = itself.look()?;
    if rights != now {
        return Err(io::Error::other("its permissions changed since"));
    }
    if kind != FileType::Directory {
        return Ok(());
    }
    set_mode(&itself, now[0] | to[0])
}

fn settle(path: &Path, [mode, owner, group]: Rights) -> io::Result<()> {
    let at = Place::new(path)?;
    let itself = Held::of(at.folder(), at.name())?;
    let (kind, [_, user, users]) = itself.look()?;
    if [user, users] != [owner, group] {
        itself.give(Some(owner), Some(group))?;
    }
    if kind == FileType::Symlink {
        return Ok(());
    }
    set_mode(&itself, mode)
}
