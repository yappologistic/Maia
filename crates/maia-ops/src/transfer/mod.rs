//! Copying and moving what the person chose into a folder, sorting files into folders, and
//! syncing one folder into another.

mod copying;
mod decide;
mod moving;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use maia_base::folder::Id;
use maia_base::work::lock;

use crate::job::clash::Conflict;
use crate::job::outcome::Note;
use crate::job::{Along, Work, is_folder, throw_away};
use crate::place::Place;
use crate::trash::AT_ONCE;
use copying::{Copying, Found};
use decide::{Decided, Decider, Replaced};
pub(crate) use moving::Mover;

/// Things to copy or move into a folder.
#[derive(Clone, Debug, Default)]
pub struct Transfer {
    /// What goes.
    pub sources: Vec<PathBuf>,
    /// The folder it goes into.
    pub into: PathBuf,
    /// What was decided about names that are taken, by the path of the one coming.
    pub decided: HashMap<PathBuf, Conflict>,
    /// What happens to the others whose names turn out to be taken.
    pub otherwise: Conflict,
}

impl Transfer {
    /// `sources` into `into`, keeping both where a name is taken.
    pub fn new(sources: Vec<PathBuf>, into: impl Into<PathBuf>) -> Self {
        Self {
            sources,
            into: into.into(),
            ..Self::default()
        }
    }

    pub(crate) fn conflict(&self, source: &Path) -> &Conflict {
        self.decided.get(source).unwrap_or(&self.otherwise)
    }
}

/// Where something goes.
#[derive(Clone, Debug)]
pub(crate) enum Target {
    /// This name, or the next one that is free.
    Beside(Place),
    /// This name, and nothing may be there.
    Exactly(Place),
    /// The place of what is there, which goes to the trash.
    Over(Place),
    /// This name and no other, whatever is there.
    Mirror(Place),
    /// Into the folder that is there.
    Merge(Place),
}

impl Target {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Beside(place)
            | Self::Exactly(place)
            | Self::Over(place)
            | Self::Mirror(place)
            | Self::Merge(place) => place,
        }
    }
}

/// Copies a transfer.
pub(crate) fn copy(work: &Work<'_>, transfer: &Transfer) {
    let size = crate::measure::size_of(&transfer.sources, work.state.cancel_signal());
    work.expect(size);
    let Some(mut decider) = Decider::new(work, transfer) else {
        return;
    };
    let paths = transfer.sources.iter().map(PathBuf::as_path);
    let mut copying = Copying::new(work, paths.chain([transfer.into.as_path()]));
    for (index, source) in transfer.sources.iter().enumerate() {
        if work.state.stop() {
            break;
        }
        let rest = transfer.sources.get(index + 1..).unwrap_or_default();
        // A name one of the files on their way will take is as good as taken, and nothing waits
        // for the answer to a question about something else.
        if source.file_name().is_some_and(|name| copying.has(name)) || decider.will_ask(source) {
            copying.finish();
        }
        match decider.decide(source, rest) {
            Decided::Cancelled => break,
            Decided::Skip => work.state.item_done(),
            // A copy of something to where it is already is a second one of it.
            Decided::Same(found, place) => copying.add(found, Target::Beside(place)),
            Decided::Go(found, target) => copying.add(found, target),
        }
    }
    copying.finish();
}

/// Moves a transfer.
pub(crate) fn relocate(work: &Work<'_>, transfer: &Transfer) {
    let Some(mut decider) = Decider::new(work, transfer) else {
        return;
    };
    let mut mover = Mover::new(work);
    let mut along = Along::default();
    let mut before = HashSet::new();
    let mut replaced = Replaced::default();
    for (index, source) in transfer.sources.iter().enumerate() {
        if work.state.stop() {
            break;
        }
        // From another disk it is still there, until all has arrived. Named twice it goes once.
        if along.holds(source) || !before.insert(source) {
            work.state.item_done();
            continue;
        }
        if let Err(error) = replaced.look(source) {
            work.state.problem(source, &error);
            work.state.item_done();
            continue;
        }
        let rest = transfer.sources.get(index + 1..).unwrap_or_default();
        match decider.decide(source, rest) {
            Decided::Cancelled => break,
            Decided::Skip | Decided::Same(..) => work.state.item_done(),
            Decided::Go(_, target) => {
                let is_folder = is_folder(source);
                if mover.go(source, &target) && is_folder {
                    along.add(source);
                }
                // Also when only some of it came: what was there is in the trash all the same.
                if let Target::Over(place) = &target
                    && work.state.is_fresh(&place.path())
                {
                    replaced.add(place.path());
                }
            }
        }
    }
    mover.finish();
}

/// Moves each file into a folder of its own, which is made when it is missing.
pub(crate) fn sort(work: &Work<'_>, moves: &[(PathBuf, PathBuf)]) {
    let mut mover = Mover::new(work);
    let mut made = Vec::new();
    for (source, folder) in moves {
        if work.state.stop() {
            break;
        }
        let name = source.file_name().unwrap_or_default();
        let target = make_folders(folder, &mut made, |at| std::fs::create_dir(at))
            .and_then(|()| Place::new(&folder.join(name)));
        match target {
            Ok(place) if source.parent() == Some(folder) => drop(place),
            Ok(place) => {
                mover.go(source, &Target::Beside(place));
                continue;
            }
            Err(error) => work.state.problem(folder, &error),
        }
        work.state.item_done();
    }
    mover.finish();
    // Those nothing went into after all are taken away again.
    let empty = take_empty(&made);
    made.retain(|folder| !empty.contains(folder));
    lock(&work.state.ledger).folders = made;
}

/// Takes those of `folders` away, each before what is in it, that have nothing in them. Gives those
/// back in the same order.
pub(crate) fn take_empty(folders: &[PathBuf]) -> Vec<PathBuf> {
    let inner_first = folders.iter().rev();
    let gone = inner_first.filter(|folder| std::fs::remove_dir(folder).is_ok());
    let mut gone: Vec<PathBuf> = gone.cloned().collect();
    gone.reverse();
    gone
}

/// Makes `folder` and those above it that are missing with `make`, and adds them to `made`,
/// outermost first.
pub(crate) fn make_folders(
    folder: &Path,
    made: &mut Vec<PathBuf>,
    make: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let missing = |at: &&Path| !at.exists();
    let mut missing: Vec<&Path> = folder.ancestors().take_while(missing).collect();
    while let Some(folder) = missing.pop() {
        match make(folder) {
            Ok(()) => made.push(folder.to_path_buf()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && folder.is_dir() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Copies each `from` to exactly its `to`, over what is there, then puts `remove` in the trash:
/// last, so that nothing is gone when copying fails.
pub(crate) fn sync(work: &Work<'_>, copies: &[(PathBuf, PathBuf)], remove: &[PathBuf]) {
    let sources: Vec<PathBuf> = copies.iter().map(|(from, _)| from.clone()).collect();
    work.expect(crate::measure::size_of(
        &sources,
        work.state.cancel_signal(),
    ));
    work.state
        .items
        .set_total((copies.len() + remove.len()) as u64);
    let paths = copies
        .iter()
        .flat_map(|(from, to)| [from.as_path(), to.as_path()]);
    let mut copying = Copying::new(work, paths);
    let (mut last_from, mut last) = (None, None::<Place>);
    for (from, to) in copies {
        if work.state.stop() {
            break;
        }
        let place = match &last {
            Some(last) => last.near(to),
            None => Place::new(to),
        };
        let found = place.map_err(|error| (to, error)).and_then(|place| {
            match Found::at(from, &mut last_from) {
                Ok(found) => Ok((found, place)),
                Err(error) => Err((from, error)),
            }
        });
        match found {
            Ok((found, place)) => {
                last = Some(place.clone());
                copying.add(found, Target::Mirror(place));
            }
            Err((path, error)) => {
                work.state.problem(path, &error);
                work.state.item_done();
            }
        }
    }
    copying.finish();
    throw_extra(work, copies, remove);
}

/// Puts `remove` in the trash, except what came with `copies`, or all of it when one of those did
/// not arrive.
fn throw_extra(work: &Work<'_>, copies: &[(PathBuf, PathBuf)], remove: &[PathBuf]) {
    // What is to go may be the old name of what did not arrive, and the only one there.
    let is_short = !lock(&work.state.ledger).problems.is_empty();
    let mut arrived = Arrived::new(copies);
    let mut throwing = work.trash.throwing();
    for some in remove.chunks(AT_ONCE) {
        if work.state.stop() {
            return;
        }
        let mut going = Vec::with_capacity(some.len());
        for path in some {
            let stays = if is_short {
                Note::Stayed
            } else if arrived.has(path) {
                Note::Arrived
            } else {
                going.push(path.clone());
                continue;
            };
            work.state.remark(path, stays);
            work.state.item_done();
        }
        let gone = throw_away(work, &mut throwing, &going);
        lock(&work.state.ledger).gone.extend(gone);
    }
}

/// What a sync copied, by folder. A disk that takes "A.jpg" and "a.jpg" for one name has the new
/// file also under the old name, which the plan takes for something only that side has.
struct Arrived<'a> {
    names: HashMap<&'a Path, Vec<&'a Path>>,
    /// The files copied into the folder looked at last. Some disks number their files anew when
    /// they are looked at again, so they are not asked long before.
    last: Option<(&'a Path, HashSet<Id>)>,
}

impl<'a> Arrived<'a> {
    fn new(copies: &'a [(PathBuf, PathBuf)]) -> Self {
        let mut names: HashMap<_, Vec<_>> = HashMap::new();
        for (_, to) in copies {
            if let Some(folder) = to.parent() {
                names.entry(folder).or_default().push(to.as_path());
            }
        }
        Self { names, last: None }
    }

    /// Whether what is at `path` is one of them.
    fn has(&mut self, path: &'a Path) -> bool {
        let number = |path: &Path| Some(Place::new(path).ok()?.look().ok()?.id);
        let Some((folder, names)) = path
            .parent()
            .and_then(|folder| self.names.get_key_value(folder))
        else {
            return false;
        };
        if self.last.as_ref().is_none_or(|(last, _)| last != folder) {
            let numbers = names.iter().filter_map(|path| number(path)).collect();
            self.last = Some((folder, numbers));
        }
        let files = self.last.as_ref().map(|(_, files)| files);
        number(path).is_some_and(|number| files.is_some_and(|files| files.contains(&number)))
    }
}

/// Takes the empty folder at `place` away.
pub(crate) fn remove_empty(place: &Place) -> io::Result<()> {
    place.folder().remove_folder(place.name())
}
