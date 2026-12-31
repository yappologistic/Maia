//! What the engine can be asked to do.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::meant::Meant;
use maia_base::names::shown;
use maia_base::the_bin;
use maia_base::work::lock;

use super::disks::{Disk, device_of, disks_of};
use super::outcome::{Changed, Ledger, Outcome};
use super::words::{Label, Verb, counted, named};
use super::{Work, name_of, small};
use crate::administrator::Errand;
use crate::convert::{self, Conversion};
use crate::picture;
use crate::place::Place;
use crate::renew::Version;
use crate::transfer::{self, Transfer};
use crate::trash::Item;
use crate::undo::{self, Change, Kind, Made, Record, Undoing};
use crate::{archive, music, permissions, rename};

/// Something that changes files.
#[derive(Clone, Debug)]
pub enum Task {
    /// Copies things into a folder.
    Copy(Transfer),
    /// Moves things into a folder.
    Move(Transfer),
    /// Makes links to things in a folder, each named "… (link)", or as they are when `plain`.
    Link {
        /// What they lead to.
        targets: Vec<PathBuf>,
        /// Where they are made.
        into: PathBuf,
        /// Keep the name, where it is free.
        plain: bool,
    },
    /// Makes an empty folder in a folder, under this name or the next that is free.
    NewFolder(PathBuf, OsString),
    /// Makes an empty file in a folder, under this name or the next that is free.
    NewFile(PathBuf, OsString),
    /// Gives each path a new name in its folder.
    Rename(Vec<(PathBuf, OsString)>),
    /// Puts things in the trash.
    Trash(Vec<PathBuf>),
    /// Deletes things for good, each only while it is what the person was asked about.
    Delete(Vec<Meant>),
    /// Puts things from the trash back where they were.
    Restore(Vec<Item>),
    /// The same, and what has their places by now goes to the trash.
    RestoreOver(Vec<Item>),
    /// Deletes things in the trash for good, each with what its file was as the person was asked.
    Purge(Vec<(Item, Meant)>),
    /// Moves each file into the folder beside it in the pair, which is made when it is missing.
    Sort {
        /// The files and their folders.
        moves: Vec<(PathBuf, PathBuf)>,
        /// What it is about: "Downloads by kind".
        what: String,
    },
    /// Makes a folder like another, as [planned](crate::compare::plan).
    Sync {
        /// Each copied to exactly there; what is there goes to the trash.
        copies: Vec<(PathBuf, PathBuf)>,
        /// Goes to the trash.
        remove: Vec<PathBuf>,
    },
    /// Puts an earlier version of a file, kept elsewhere, where the file is. What is there goes to
    /// the trash.
    PutBack {
        /// The version.
        version: PathBuf,
        /// Where it goes: over the file, or beside it under a name that is free.
        to: PathBuf,
    },
    /// Writes something pasted into a file in a folder, see [`paste::name`](crate::paste::name).
    Paste {
        /// The folder.
        into: PathBuf,
        /// The file's name, or the next that is free.
        name: OsString,
        /// What is in it.
        bytes: Arc<[u8]>,
    },
    /// Changes who owns things and what may be done with them.
    Permissions {
        /// Of what.
        paths: Vec<PathBuf>,
        /// How.
        change: permissions::Change,
        /// All that is inside as well.
        deep: bool,
    },
    /// Does something as administrator. The password is asked for first.
    Administrator(Errand),
    /// Unpacks an archive into a folder.
    Extract {
        /// The archive.
        archive: PathBuf,
        /// What of it, by paths inside it; everything when there are none. That gets a folder
        /// named after the archive, unless one thing holds it all already.
        paths: Vec<PathBuf>,
        /// The folder.
        into: PathBuf,
    },
    /// Makes an archive, of the kind that its name says.
    Compress {
        /// Of what.
        sources: Vec<PathBuf>,
        /// The archive, or the next name that is free.
        to: PathBuf,
        /// How hard to press.
        level: archive::Level,
        /// To lock it with; a zip or 7z only.
        password: Option<archive::Secret>,
    },
    /// Changes what is in an archive.
    ChangeArchive {
        /// The archive.
        archive: PathBuf,
        /// How.
        change: archive::Change,
    },
    /// Turns, resizes or crops pictures.
    Picture(picture::Edit),
    /// Turns files into other formats.
    Convert(Conversion),
    /// Changes the tags of sound files.
    MusicTags {
        /// Of which.
        files: Vec<PathBuf>,
        /// What.
        changes: music::Changes,
    },
    /// Takes a change back, or does it again.
    Undo(Undoing),
}

impl Task {
    /// What it does, for its card and for Undo.
    pub fn label(&self) -> Label {
        let to_trash = |what: String| Label::new(Verb::Move, what + concat!(" to ", the_bin!()));
        match self {
            Self::Copy(transfer) => Label::new(Verb::Copy, named(&transfer.sources)),
            Self::Move(transfer) => Label::new(Verb::Move, named(&transfer.sources)),
            Self::Link { targets, .. } => Label::new(Verb::Link, named(targets)),
            Self::NewFolder(_, name) | Self::NewFile(_, name) => {
                Label::new(Verb::Create, shown(name))
            }
            Self::Rename(plan) => match plan.as_slice() {
                [(from, to)] => {
                    let what = format!("{} to {}", name_of(from), shown(to));
                    Label::new(Verb::Rename, what)
                }
                _ => Label::new(Verb::Rename, named(plan.iter().map(|(from, _)| from))),
            },
            Self::Trash(paths) => to_trash(named(paths)),
            Self::Delete(paths) => Label::new(Verb::Delete, named(paths)),
            Self::Restore(items) | Self::RestoreOver(items) => Label::new(
                Verb::Restore,
                named(items.iter().map(|item| &item.original)),
            ),
            Self::Purge(items) => {
                let items = items.iter().map(|(item, _)| &item.original);
                Label::new(Verb::Delete, named(items))
            }
            Self::Sort { what, .. } => Label::new(Verb::Tidy, what),
            Self::Sync { copies, remove } => {
                let folder = copies.first().map(|(_, to)| to).or(remove.first());
                let folder = folder.and_then(|path| path.parent()).map(name_of);
                Label::new(Verb::Sync, format!("into {}", folder.unwrap_or_default()))
            }
            Self::PutBack { to, .. } => Label::new(Verb::Restore, name_of(to)),
            Self::Paste { name, .. } => Label::new(Verb::Paste, shown(name)),
            Self::Permissions { paths, .. } => {
                Label::new(Verb::Change, format!("permissions of {}", named(paths)))
            }
            Self::Administrator(errand) => errand.label(),
            Self::Extract { archive, paths, .. } => {
                Label::new(Verb::Extract, archive::what(archive, paths))
            }
            Self::Compress { to, .. } => {
                Label::new(Verb::Compress, format!("into {}", name_of(to)))
            }
            Self::ChangeArchive { archive, change } => change.label(archive),
            Self::Picture(edit) => edit.label(),
            Self::Convert(conversion) => conversion.label(),
            Self::MusicTags { files, .. } => {
                let what = format!("the tags of {}", counted(files, "files"));
                Label::new(Verb::Change, what)
            }
            Self::Undo(undoing) => {
                let verb = if undoing.again {
                    Verb::Redo
                } else {
                    Verb::Undo
                };
                Label::new(verb, format!("“{}”", undoing.change.label))
            }
        }
    }

    /// How many things it was given.
    pub(super) fn count(&self) -> u64 {
        let count = match self {
            Self::Copy(transfer) | Self::Move(transfer) => transfer.sources.len(),
            Self::Link { targets: paths, .. }
            | Self::Trash(paths)
            | Self::Permissions { paths, .. } => paths.len(),
            Self::Delete(things) => things.len(),
            Self::NewFolder(..)
            | Self::NewFile(..)
            | Self::Paste { .. }
            | Self::PutBack { .. }
            | Self::Administrator(_) => 1,
            Self::Extract { paths, .. } => paths.len().max(1),
            Self::Compress { sources, .. } => sources.len(),
            Self::ChangeArchive { change, .. } => change.count(),
            Self::Rename(plan) => plan.len(),
            Self::Restore(items) | Self::RestoreOver(items) => items.len(),
            Self::Purge(items) => items.len(),
            Self::Sort { moves, .. } => moves.len(),
            Self::Sync { copies, remove } => copies.len() + remove.len(),
            Self::Picture(edit) => edit.pictures().len(),
            Self::Convert(conversion) => conversion.sources.len(),
            Self::MusicTags { files, .. } => files.len(),
            Self::Undo(undoing) => undoing.change.kind.count(),
        };
        count as u64
    }

    /// The disks it moves data on; none for one that need not wait for its turn. A move within
    /// one disk is a rename, and only moves to another count.
    pub(super) fn disks(&self) -> Vec<Disk> {
        let far = |pairs: &[(PathBuf, PathBuf)], back: bool| {
            let cross = |(from, to): &&(PathBuf, PathBuf)| device_of(from) != device_of(to);
            let paths = pairs.iter().filter(cross);
            let paths = paths.flat_map(|(from, to)| if back { [to, from] } else { [from, to] });
            disks_of(paths.map(PathBuf::as_path))
        };
        match self {
            Self::Copy(transfer) => {
                let sources = transfer.sources.iter().map(PathBuf::as_path);
                disks_of(sources.chain([transfer.into.as_path()]))
            }
            Self::Move(transfer) => {
                let to = device_of(&transfer.into);
                let cross = |from: &&PathBuf| device_of(from) != to;
                let paths = transfer.sources.iter().filter(cross).map(PathBuf::as_path);
                let mut paths: Vec<&Path> = paths.collect();
                if !paths.is_empty() {
                    paths.push(&transfer.into);
                }
                disks_of(paths)
            }
            Self::Sync { copies, .. } => {
                let paths = copies.iter().flat_map(|(from, to)| [from, to]);
                disks_of(paths.map(PathBuf::as_path))
            }
            Self::PutBack { version, to } => disks_of([version.as_path(), to.as_path()]),
            Self::Sort { moves, .. } => far(moves, false),
            Self::Extract { archive, into, .. } => disks_of([archive.as_path(), into.as_path()]),
            Self::Compress { sources, to, .. } => {
                let sources = sources.iter().map(PathBuf::as_path);
                disks_of(sources.chain([to.as_path()]))
            }
            Self::ChangeArchive { archive, .. } => disks_of([archive.as_path()]),
            Self::Undo(undoing) => match &undoing.change.kind {
                Kind::Move(pairs)
                | Kind::MovedOver(pairs, _)
                | Kind::Merged(pairs, ..)
                | Kind::Sorted(pairs, _) => far(pairs, !undoing.again),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The files that it writes anew where they are. Each is another file afterwards, and on Windows
    /// there is a moment in which its folder has none of that name.
    pub fn renews(&self) -> &[PathBuf] {
        match self {
            Self::Picture(picture::Edit::Turn { pictures, .. }) => pictures,
            Self::MusicTags { files, .. } => files,
            _ => &[],
        }
    }

    /// The places of what it replaces, as far as the person is not asked about them on the way.
    pub(super) fn replaces(&self) -> Vec<PathBuf> {
        let changed = |paths: &[PathBuf]| -> Vec<PathBuf> {
            // What a link leads to is changed.
            let real = |path: &PathBuf| path.canonicalize().ok();
            paths.iter().filter_map(real).collect()
        };
        match self {
            Self::Sync { copies, .. } => copies.iter().map(|(_, to)| to.clone()).collect(),
            Self::PutBack { to, .. } => vec![to.clone()],
            Self::Picture(edit) => changed(&edit.replaced()),
            Self::MusicTags { files, .. } => changed(files),
            Self::ChangeArchive { archive, .. } => changed(std::slice::from_ref(archive)),
            _ => Vec::new(),
        }
    }

    pub(super) fn run(&self, work: &Work<'_>) -> Outcome {
        let state = work.state;
        match self {
            Self::Copy(transfer) => transfer::copy(work, transfer),
            Self::Move(transfer) => transfer::relocate(work, transfer),
            Self::Link {
                targets,
                into,
                plain,
            } => small::link(work, targets, into, *plain),
            Self::NewFolder(folder, name) => {
                small::create(work, folder, name, |part| fs::create_dir(part));
            }
            Self::NewFile(folder, name) => {
                small::create(work, folder, name, |part| {
                    fs::File::create_new(part).map(drop)
                });
            }
            Self::Rename(plan) => {
                // What is in a folder first, as its path is another one afterwards.
                let mut inner_first = plan.clone();
                inner_first.sort_by_key(|(from, _)| Reverse(from.components().count()));
                rename::run(work, &inner_first);
            }
            Self::Trash(paths) => {
                let gone = small::throw_away(work, &mut work.trash.throwing(), paths);
                lock(&state.ledger).gone = gone;
            }
            Self::Delete(paths) => small::delete(work, paths),
            Self::Restore(items) => small::restore(work, items, false),
            Self::RestoreOver(items) => small::restore(work, items, true),
            Self::Purge(items) => small::purge(work, items),
            Self::Sort { moves, .. } => transfer::sort(work, moves),
            Self::Sync { copies, remove } => transfer::sync(work, copies, remove),
            Self::PutBack { version, to } => {
                transfer::sync(work, &[(version.clone(), to.clone())], &[]);
            }
            Self::Paste { into, name, bytes } => small::paste(work, into, name, bytes),
            Self::Permissions {
                paths,
                change,
                deep,
            } => small::change_permissions(work, paths, change, *deep),
            Self::Administrator(errand) => small::administrator(work, errand),
            Self::Extract {
                archive,
                paths,
                into,
            } => archive::extract(work, archive, paths, into),
            Self::Compress {
                sources,
                to,
                level,
                password,
            } => archive::compress(work, sources, to, *level, password.as_ref()),
            Self::ChangeArchive { archive, change } => archive::change(work, archive, change),
            Self::Picture(edit) => picture::run(work, edit),
            Self::Convert(conversion) => convert::run(work, conversion),
            Self::MusicTags { files, changes } => music::write(work, files, changes),
            Self::Undo(undoing) => return self.undone(work, undoing),
        }
        self.outcome(&lock(&state.ledger))
    }

    /// What comes of it when it is over before it began. The lists of changes wait for each Undo.
    pub(super) fn not_begun(&self) -> Outcome {
        Outcome {
            record: matches!(self, Self::Undo(_)).then_some(Record::Untried),
            ..Outcome::default()
        }
    }

    /// Goes back or on by one step, and writes down what is left of it to be taken back.
    fn undone(&self, work: &Work<'_>, undoing: &Undoing) -> Outcome {
        let done = undo::run(work, undoing).map(|kind| Change {
            label: undoing.change.label.clone(),
            left: left(&kind, !undoing.again),
            kind,
        });
        let mut outcome = self.outcome(&lock(&work.state.ledger));
        outcome.record = Some(if undoing.again {
            Record::Redone(done)
        } else {
            Record::Undone(done)
        });
        outcome
    }

    /// What the listings and Undo get from what was written down.
    fn outcome(&self, ledger: &Ledger) -> Outcome {
        let mut changed = Changed::default();
        let moved = self.moves();
        for (from, to) in &ledger.pairs {
            if moved {
                changed.went(from);
            }
            changed.came(to);
        }
        let emptied = ledger.emptied.iter().map(|(path, _)| path);
        for path in ledger.gone.iter().chain(emptied) {
            changed.went(path);
        }
        let came = ledger.restored.iter().chain(&ledger.left_both);
        for path in came.chain(&ledger.touched).chain(&ledger.folders) {
            changed.came(path);
        }
        changed.tidy();
        let mut made = if moved {
            in_the_end(&ledger.pairs)
        } else {
            ledger.pairs.iter().map(|(_, to)| to.clone()).collect()
        };
        made.extend(ledger.restored.iter().cloned());
        let change = self.kind(ledger).filter(|kind| kind.count() > 0);
        let change = change.map(|kind| Change {
            label: self.label().change(),
            left: if ledger.left.is_empty() {
                left(&kind, false)
            } else {
                ledger.left.clone()
            },
            kind,
        });
        let renewed = &ledger.renewed;
        let record = match change {
            Some(change) if renewed.is_empty() => Some(Record::New(change)),
            // Turned again, with nothing new for Undo.
            None if !ledger.renewed_ours => None,
            change => Some(Record::Renewed(change, renewed.clone())),
        };
        Outcome {
            changed,
            made,
            record,
            ..Outcome::default()
        }
    }

    /// Whether what it has pairs for left where it was.
    fn moves(&self) -> bool {
        matches!(
            self,
            Self::Move(_) | Self::Rename(_) | Self::Sort { .. } | Self::Undo(_)
        )
    }

    /// What Undo has to take back.
    fn kind(&self, ledger: &Ledger) -> Option<Kind> {
        let pairs = || ledger.pairs.clone();
        let made = || ledger.pairs.iter().map(|(_, to)| to.clone()).collect();
        let replaced = || ledger.replaced.clone();
        let over = !ledger.replaced.is_empty();
        Some(match self {
            Self::Copy(_) | Self::PutBack { .. } if over => Kind::Copied(made(), replaced()),
            Self::Picture(edit) if edit.is_in_place() => Kind::Replaced(replaced()),
            Self::Restore(_) | Self::RestoreOver(_) if !ledger.folders.is_empty() => {
                Kind::Restored(ledger.restored.clone(), replaced(), ledger.folders.clone())
            }
            Self::Restore(_) => Kind::Created(ledger.restored.clone()),
            Self::RestoreOver(_) => Kind::Copied(ledger.restored.clone(), replaced()),
            Self::Copy(_)
            | Self::Link { .. }
            | Self::NewFolder(..)
            | Self::NewFile(..)
            | Self::Paste { .. }
            | Self::PutBack { .. }
            | Self::Extract { .. }
            | Self::Compress { .. }
            | Self::Picture(_)
            | Self::Convert(_) => Kind::Created(made()),
            Self::ChangeArchive { .. } | Self::MusicTags { .. } => Kind::Replaced(replaced()),
            Self::Move(_) if !ledger.emptied.is_empty() => {
                Kind::Merged(pairs(), replaced(), ledger.emptied.clone())
            }
            Self::Move(_) if over => Kind::MovedOver(pairs(), replaced()),
            Self::Move(_) => Kind::Move(pairs()),
            Self::Rename(_) => Kind::Rename(pairs()),
            Self::Trash(_) => Kind::Trashed(ledger.gone.clone()),
            Self::Sort { .. } => Kind::Sorted(pairs(), ledger.folders.clone()),
            Self::Sync { .. } => Kind::Synced(made(), replaced(), ledger.gone.clone()),
            Self::Permissions { .. } => Kind::Permitted(ledger.rights.clone()),
            // For good, not ours to take back, or recorded by itself.
            Self::Delete(_) | Self::Purge(_) | Self::Administrator(_) | Self::Undo(_) => {
                return None;
            }
        })
    }
}

/// How what goes to the trash when `kind` is taken back, or done `again`, is now; a link itself.
fn left(kind: &Kind, again: bool) -> Made {
    let mut last: Option<Place> = None;
    let mut left = Made::new();
    for path in kind.thrown(again) {
        let place = match &last {
            Some(last) => last.near(path),
            None => Place::new(path),
        };
        let Ok(place) = place else { continue };
        if let Ok(about) = place.look() {
            left.push((path.clone(), Version::from(&about)));
        }
        last = Some(place);
    }
    left
}

/// Where all that went by `pairs`, one after the other, is in the end: a folder that got another
/// name after what is in it took that along. Then what is in no other comes first.
fn in_the_end(pairs: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    let turns: HashMap<&Path, (usize, &Path)> = pairs
        .iter()
        .enumerate()
        .map(|(turn, (from, to))| (from.as_path(), (turn, to.as_path())))
        .collect();
    let mut is_nested = false;
    let mut all: Vec<PathBuf> = Vec::with_capacity(pairs.len());
    for (turn, (_, to)) in pairs.iter().enumerate() {
        let mut path = to.clone();
        // From the inside out: what is further out went later.
        for folder in to.ancestors().skip(1) {
            if let Some((later, went)) = turns.get(folder)
                && *later > turn
                && let Ok(rest) = path.strip_prefix(folder)
            {
                path = went.join(rest);
                is_nested = true;
            }
        }
        all.push(path);
    }
    if is_nested {
        all.sort_by_key(|path| path.components().count());
    }
    all
}
