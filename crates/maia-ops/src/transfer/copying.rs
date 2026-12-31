//! Copies one thing after the other to where it goes. Small files that only need a free name are
//! gathered and copied several at once.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::folder::{About, Kind};
use maia_base::work::lock;

use super::Target;
use crate::copy::{Copied, Copier, Failure, Piece, Purpose};
use crate::job::Work;
use crate::landing::{self, Old};
use crate::place::{Place, folded};
use crate::remove;
use crate::renew::Version;
use crate::undo::{Emptied, Made};

/// Files up to this size are gathered. A larger one keeps the disk busy by itself.
const SMALL: u64 = 1 << 20;
/// How many are gathered before they are copied and get their names.
const RUN: usize = 1024;

/// Something that is there, as it was found.
#[derive(Clone, Debug)]
pub(super) struct Found {
    pub(super) place: Place,
    pub(super) about: About,
}

impl Found {
    /// What is at `path`. `last` is where something was found before: most are in one folder.
    pub(super) fn at(path: &Path, last: &mut Option<Place>) -> io::Result<Self> {
        let place = match last {
            Some(last) => last.near(path)?,
            None => Place::new(path)?,
        };
        *last = Some(place.clone());
        let about = place.look()?;
        Ok(Self { place, about })
    }
}

pub(super) struct Copying<'a> {
    work: &'a Work<'a>,
    copier: Copier<'a>,
    /// Small files on their way, and the place each is for.
    run: Vec<(Piece, Target)>,
    /// Their names, [`folded`].
    names: HashSet<String>,
}

impl<'a> Copying<'a> {
    /// `paths` are all those that take part, for how many files their disks can take at once.
    pub(super) fn new<'p>(work: &'a Work<'a>, paths: impl Iterator<Item = &'p Path>) -> Self {
        Self {
            work,
            copier: work.copier(Purpose::Copy, paths),
            run: Vec::new(),
            names: HashSet::new(),
        }
    }

    /// Whether a file gathered will take `name`.
    pub(super) fn has(&self, name: &OsStr) -> bool {
        self.names.contains(&folded(name))
    }

    /// Copies `found` to `target`, now or with those that follow.
    pub(super) fn add(&mut self, found: Found, target: Target) {
        let Found { place: from, about } = found;
        let what = about.kind;
        let small = what != Kind::Folder && about.size <= SMALL;
        if small && !matches!(target, Target::Merge(_)) {
            let place = target.place();
            self.names.insert(folded(place.name()));
            let to = place.part_for(place.name());
            self.run.push((
                Piece {
                    from,
                    what: Some(what),
                    to,
                    merge: false,
                },
                target,
            ));
            if self.run.len() >= RUN {
                self.finish();
            }
            return;
        }
        // In the order they came, so that names are given in it too.
        self.finish();
        let (piece, target) = piece_for(from, target);
        let copied = self.copier.copy(&piece);
        self.land(&piece, &target, copied);
    }

    /// Copies what is gathered.
    pub(super) fn finish(&mut self) {
        let run = std::mem::take(&mut self.run);
        self.names.clear();
        let (pieces, targets): (Vec<_>, Vec<_>) = run.into_iter().unzip();
        let copied = self.copier.copy_all(&pieces);
        for ((piece, target), copied) in pieces.iter().zip(&targets).zip(copied) {
            self.land(piece, target, copied);
        }
    }

    fn land(&self, piece: &Piece, target: &Target, copied: Result<Copied, Failure>) {
        let source = piece.from.path();
        match copied {
            Ok(copied) => {
                let mut landed = settle(self.work, piece, target, copied);
                lock(&self.work.state.ledger).left.append(&mut landed.left);
                landed.write_down(self.work);
            }
            Err(failure) => self.work.fail(&source, &failure),
        }
        self.work.state.item_done();
    }
}

/// How something is copied to get to `target`: a merge goes into the folder itself, anything else
/// is made under a hidden name first.
pub(super) fn piece_for(from: Place, target: Target) -> (Piece, Target) {
    let place = target.place();
    let merge = matches!(target, Target::Merge(_));
    let to = if merge {
        place.clone()
    } else {
        place.part_for(place.name())
    };
    let piece = Piece {
        from,
        what: None,
        to,
        merge,
    };
    (piece, target)
}

/// What came of putting copies in their places.
#[derive(Debug, Default)]
pub(super) struct Landed {
    /// From where to where.
    pub(super) pairs: Vec<(PathBuf, PathBuf)>,
    /// How each looked where it went to.
    pub(super) left: Made,
    pub(super) replaced: Vec<PathBuf>,
    /// The folders that became one with another, and go.
    pub(super) emptied: Vec<Emptied>,
    /// Everything is where it should be, and nothing was left out.
    pub(super) whole: bool,
}

impl Landed {
    /// Puts `part` where the older `to` is. That one is in the trash then, or gone.
    pub(super) fn over(
        &mut self,
        work: &Work<'_>,
        part: &Place,
        to: &Place,
        from: &Path,
    ) -> io::Result<Place> {
        if is_itself(from, part, to) {
            return Err(io::Error::other("it is in that folder already"));
        }
        let (to, old) = landing::over_older(part, to, from, work)?;
        if matches!(old, Old::Trashed(_)) {
            self.replaced.push(to.path());
        }
        Ok(to)
    }

    /// Writes down that the copy `part` of `from` was `put` in its place. What fails is said, and
    /// the copy taken away.
    fn note(&mut self, work: &Work<'_>, part: &Place, from: PathBuf, put: io::Result<Place>) {
        match put {
            Ok(place) => {
                work.state.came(&place.path());
                if let Ok(about) = place.look() {
                    self.left.push((place.path(), Version::from(&about)));
                }
                self.pairs.push((from, place.path()));
            }
            Err(error) => {
                let _ = remove::ours(part);
                work.state.problem(&from, &error);
                self.whole = false;
            }
        }
    }

    /// Writes down what was copied into a folder that was there, and puts what waits beside older
    /// files in their places.
    fn merge(&mut self, work: &Work<'_>, folder: &Place, copied: Copied) {
        let mut last = None;
        for (_, made) in &copied.made {
            work.state.came(made);
            if let Ok(found) = Found::at(made, &mut last) {
                let version = Version::from(&found.about);
                self.left.push((made.clone(), version));
            }
        }
        // Nothing is to be held that what follows may replace.
        drop(last);
        for part in copied.parts {
            let at = folder.near(&part.now);
            match at.and_then(|at| at.near(&part.to).map(|to| (at, to))) {
                Ok((at, to)) => {
                    let put = self.over(work, &at, &to, &part.from);
                    self.note(work, &at, part.from, put);
                }
                Err(error) => {
                    // Its folder went somewhere else meanwhile, with the copy.
                    work.state.problem(&part.from, &error);
                    self.whole = false;
                }
            }
        }
        self.pairs.extend(copied.made);
        self.emptied.extend(copied.merged);
    }

    pub(super) fn write_down(self, work: &Work<'_>) {
        let mut ledger = lock(&work.state.ledger);
        ledger.pairs.extend(self.pairs);
        ledger.replaced.extend(self.replaced);
        ledger.emptied.extend(self.emptied);
    }

    /// The originals are not to go, or could not: both are there now. The copies are shown, and
    /// Undo leaves both alone.
    pub(super) fn leave_both(self, work: &Work<'_>) {
        let made = self.pairs.into_iter().map(|(_, to)| to);
        lock(&work.state.ledger).left_both.extend(made);
    }
}

/// Whether what is at `to` is `from` itself, reached another way: the same folder on the network can
/// be there twice, with other numbers. A file would then take its own place, and be deleted as the
/// original of itself. The copy `part` tells, as nothing else has its name.
fn is_itself(from: &Path, part: &Place, to: &Place) -> bool {
    let is_there =
        from != part.path() && from.with_file_name(part.name()).symlink_metadata().is_ok();
    let id = |path: &Path| About::at(path).ok().map(|about| about.id);
    is_there && id(from).is_some_and(|this| id(&from.with_file_name(to.name())) == Some(this))
}

/// Gives what was copied its name. What fails is said, and its copy taken away.
pub(super) fn settle(work: &Work<'_>, piece: &Piece, target: &Target, copied: Copied) -> Landed {
    let mut landed = Landed {
        whole: !copied.partial,
        ..Landed::default()
    };
    let (part, source) = (&piece.to, piece.from.path());
    if let Target::Merge(_) = target {
        landed.merge(work, part, copied);
        return landed;
    }
    if copied.made.is_empty() {
        // Left out, which was said.
        return landed;
    }
    let put = match target {
        Target::Mirror(place) if work.state.is_fresh(&place.path()) => Err(io::Error::other(
            "what was just copied has this name already, or one that its disk takes for the same",
        )),
        Target::Mirror(place) if place.taken() => landed.over(work, part, place, &source),
        Target::Over(place) => landed.over(work, part, place, &source),
        Target::Mirror(place) | Target::Exactly(place) => {
            part.move_to(place).map(|()| place.clone())
        }
        Target::Beside(place) | Target::Merge(place) => landing::beside(part, place, place.name()),
    };
    landed.note(work, part, source, put);
    landed
}
