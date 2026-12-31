//! What to do with each thing a transfer brings: where it goes, and what to do when its name is
//! taken there, as decided before, answered now or answered for all.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use super::copying::Found;
use super::{Target, Transfer};
use crate::compare::newer;
use crate::job::Work;
use crate::job::clash::{Clash, Conflict, fitting};
use crate::job::outcome::Note;
use crate::place::{Place, folded_path, is_inside, valid};
use crate::trash::NoTrash;

/// What was decided.
pub(super) enum Decided {
    /// The job was cancelled while it waited for an answer.
    Cancelled,
    /// It stays where it is. Why was said, if it was not the person's own wish.
    Skip,
    /// It is in that folder already, under that name.
    Same(Found, Place),
    /// It goes there.
    Go(Found, Target),
}

pub(super) struct Decider<'a> {
    work: &'a Work<'a>,
    transfer: &'a Transfer,
    /// The folder it goes into. The name is of no meaning.
    into: Place,
    /// Its real path, for telling whether it is inside what goes there.
    real: PathBuf,
    /// The last source.
    last: Option<Place>,
    /// Its folder, and whether that is the one things go into.
    same: Option<(PathBuf, bool)>,
    /// The answer given for all.
    for_all: Option<Conflict>,
}

impl<'a> Decider<'a> {
    /// `None` when the folder cannot be opened, which is then the job's problem.
    pub(super) fn new(work: &'a Work<'a>, transfer: &'a Transfer) -> Option<Self> {
        match Place::new(&transfer.into.join("x")) {
            Ok(into) => Some(Self {
                work,
                transfer,
                into,
                real: real(&transfer.into),
                last: None,
                same: None,
                for_all: None,
            }),
            Err(error) => {
                work.state.problem(&transfer.into, &error);
                None
            }
        }
    }

    /// Whether deciding about `source` will wait for the person.
    pub(super) fn will_ask(&self, source: &Path) -> bool {
        self.for_all.is_none()
            && *self.transfer.conflict(source) == Conflict::Ask
            && source
                .file_name()
                .is_some_and(|name| self.into.beside(name).taken())
    }

    /// Decides about `source`; `rest` is what comes after it.
    pub(super) fn decide(&mut self, source: &Path, rest: &[PathBuf]) -> Decided {
        let decided = self.look(source, rest);
        decided.unwrap_or_else(|error| {
            self.work.state.problem(source, &error);
            Decided::Skip
        })
    }

    fn look(&mut self, source: &Path, rest: &[PathBuf]) -> io::Result<Decided> {
        let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let found = Found::at(source, &mut self.last)?;
        let is_folder = found.about.is_folder();
        let conflict = self.transfer.conflict(source).clone();
        let wanted: &OsStr = match &conflict {
            Conflict::Rename(new) => valid(new)?,
            _ => name,
        };
        let there = self.into.beside(wanted);
        if wanted == name && self.is_in_place(source, &found.place)? {
            return Ok(Decided::Same(found, there));
        }
        if is_folder && self.real.starts_with(real(source)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a folder can't go into itself",
            ));
        }
        if conflict == Conflict::KeepBoth {
            return Ok(Decided::Go(found, Target::Beside(there)));
        }
        let Ok(taken) = there.look() else {
            return Ok(Decided::Go(found, Target::Beside(there)));
        };
        let both = is_folder && taken.is_folder();
        // The person knows only of what was there before. Two folders can still become one.
        if !(both && matches!(conflict, Conflict::Ask | Conflict::Merge))
            && self.work.state.is_fresh(&there.path())
        {
            self.work.state.remark(source, Note::Renamed);
            return Ok(Decided::Go(found, Target::Beside(there)));
        }
        let conflict = match conflict {
            Conflict::Ask => match self.ask(source, &there, both, rest) {
                Some(answer) => answer,
                None => return Ok(Decided::Cancelled),
            },
            other => other,
        };
        let target = match fitting(conflict, both, is_folder) {
            Conflict::KeepBoth | Conflict::Ask => Target::Beside(there),
            Conflict::Rename(new) => Target::Beside(self.into.beside(valid(&new)?)),
            Conflict::Merge => Target::Merge(there),
            Conflict::Replace => Target::Over(there),
            Conflict::ReplaceOlder if newer(Some(found.about.modified), Some(taken.modified)) => {
                Target::Over(there)
            }
            Conflict::ReplaceOlder | Conflict::Skip => return Ok(Decided::Skip),
        };
        Ok(Decided::Go(found, target))
    }

    fn ask(
        &mut self,
        source: &Path,
        there: &Place,
        both: bool,
        rest: &[PathBuf],
    ) -> Option<Conflict> {
        if let Some(answer) = &self.for_all {
            return Some(answer.clone());
        }
        let taken = |other: &&PathBuf| {
            *self.transfer.conflict(other) == Conflict::Ask
                && other
                    .file_name()
                    .is_some_and(|name| self.into.beside(name).taken())
        };
        let others: Vec<Place> = rest
            .iter()
            .filter(taken)
            .filter_map(|other| Some(self.into.beside(other.file_name()?)))
            .collect();
        let clash = Clash::find(source, &there.path()).unwrap_or(Clash {
            from: source.to_path_buf(),
            there: there.path(),
            note: String::new(),
            folders: both,
            others: 0,
            no_trash: NoTrash::default(),
        });
        // Into a folder that a disk is mounted on, what is merged goes to that disk.
        let there = there.path();
        let inside = both.then(|| there.read_dir().ok()?.flatten().next());
        let inside = inside.flatten().map(|entry| entry.path());
        // The answer may be for the others too.
        let also = others.iter().map(Place::path);
        let places: Vec<PathBuf> = [there.clone()]
            .into_iter()
            .chain(inside)
            .chain(also)
            .collect();
        let mut no_trash = NoTrash::of(self.work.trash, places.iter().map(PathBuf::as_path));
        if both {
            no_trash.see(&there);
        }
        let clash = Clash {
            others: others.len(),
            no_trash: no_trash.clone(),
            ..clash
        };
        let answer = self.work.state.ask(clash)?;
        self.work.state.tell(no_trash);
        if answer.for_all {
            self.for_all = Some(answer.conflict.clone());
        }
        Some(answer.conflict)
    }

    /// Whether `source` is in the folder it is to go into, by whatever path that is reached.
    fn is_in_place(&mut self, source: &Path, place: &Place) -> io::Result<bool> {
        let folder = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if let Some((last, same)) = &self.same
            && last == folder
        {
            return Ok(*same);
        }
        let same = place.folder().id()? == self.into.folder().id()?;
        self.same = Some((folder.to_path_buf(), same));
        Ok(same)
    }
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// What a move replaced. What was in a folder that is in the trash by now is not looked for in the
/// one that has its place: that would be another file.
#[derive(Default)]
pub(super) struct Replaced<'a> {
    /// By their [`folded_path`].
    places: HashMap<PathBuf, Vec<PathBuf>>,
    /// The folder of the last source, and whether what was in it is out of reach.
    last: Option<(&'a Path, bool)>,
}

impl<'a> Replaced<'a> {
    pub(super) fn add(&mut self, place: PathBuf) {
        let alike = self.places.entry(folded_path(&place)).or_default();
        alike.push(place);
    }

    /// An error when `source` went to the trash with the folder it was in. That one is still held as
    /// long as all sources are from it.
    pub(super) fn look(&mut self, source: &'a Path) -> io::Result<()> {
        let folder = source.parent().unwrap_or(source);
        let is_gone = match self.last {
            Some((last, is_gone)) if last == folder => is_gone,
            _ => self.has(folder),
        };
        self.last = Some((folder, is_gone));
        if is_gone {
            let text = "the folder it was in was replaced before its turn came";
            return Err(io::Error::other(text));
        }
        Ok(())
    }

    fn has(&self, folder: &Path) -> bool {
        !self.places.is_empty()
            && (folded_path(folder).ancestors())
                .filter_map(|at| self.places.get(at))
                .flatten()
                .any(|place| is_inside(folder, place))
    }
}
