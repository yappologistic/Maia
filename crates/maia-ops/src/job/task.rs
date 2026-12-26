//! What the engine can be asked to do.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::work::lock;

use super::disks::{Disk, device_of, disks_of};
use super::outcome::{Changed, Ledger, Outcome};
use super::words::{Label, Verb, counted, named};
use super::{Work, name_of, small};
use crate::administrator::Errand;
use crate::convert::{self, Conversion};
use crate::picture;
use crate::transfer::{self, Transfer};
use crate::trash::Item;
use crate::undo::{self, Change, Kind, Record, Undoing};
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
    /// Deletes things for good.
    Delete(Vec<PathBuf>),
    /// Puts things from the trash back where they were.
    Restore(Vec<Item>),
    /// The same, and what has their places by now goes to the trash.
    RestoreOver(Vec<Item>),
    /// Deletes things in the trash for good.
    Purge(Vec<Item>),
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
        let to_trash = |what: String| Label::new(Verb::Move, what + " to the trash");
        match self {
            Self::Copy(transfer) => Label::new(Verb::Copy, named(&transfer.sources)),
            Self::Move(transfer) => Label::new(Verb::Move, named(&transfer.sources)),
            Self::Link { targets, .. } => Label::new(Verb::Link, named(targets)),
            Self::NewFolder(_, name) | Self::NewFile(_, name) => {
                Label::new(Verb::Create, name.to_string_lossy())
            }
            Self::Rename(plan) => match plan.as_slice() {
                [(from, to)] => {
                    let what = format!("{} to {}", name_of(from), to.to_string_lossy());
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
                Label::new(Verb::Delete, named(items.iter().map(|item| &item.original)))
            }
            Self::Sort { what, .. } => Label::new(Verb::Tidy, what),
            Self::Sync { copies, remove } => {
                let folder = copies.first().map(|(_, to)| to).or(remove.first());
                let folder = folder.and_then(|path| path.parent()).map(name_of);
                Label::new(Verb::Sync, format!("into {}", folder.unwrap_or_default()))
            }
            Self::PutBack { to, .. } => Label::new(Verb::Restore, name_of(to)),
            Self::Paste { name, .. } => Label::new(Verb::Paste, name.to_string_lossy()),
            Self::Permissions { paths, .. } => {
                Label::new(Verb::Change, format!("permissions of {}", named(paths)))
            }
            Self::Administrator(errand) => {
                let verb = match errand {
                    Errand::Copy(..) => Verb::Copy,
                    Errand::Move(..) => Verb::Move,
                    Errand::Delete(_) => Verb::Delete,
                    Errand::NewFolder(_) | Errand::NewFile(_) => Verb::Create,
                    Errand::Rename(..) => Verb::Rename,
                    Errand::Permissions { .. } => {
                        let what = format!("permissions of {}", errand.what());
                        return Label::new(Verb::Change, what);
                    }
                };
                Label::new(verb, errand.what())
            }
            Self::Extract { archive, paths, .. } => {
                Label::new(Verb::Extract, archive::what(archive, paths))
            }
            Self::Compress { to, .. } => {
                Label::new(Verb::Compress, format!("into {}", name_of(to)))
            }
            Self::ChangeArchive { archive, change } => {
                let verb = match change {
                    archive::Change::Add { .. } => Verb::Copy,
                    archive::Change::Delete(_) => Verb::Delete,
                    archive::Change::Rename(_) => Verb::Rename,
                    archive::Change::Make { .. } => Verb::Create,
                };
                Label::new(verb, change.what(archive))
            }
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
            | Self::Delete(paths)
            | Self::Permissions { paths, .. } => paths.len(),
            Self::NewFolder(..)
            | Self::NewFile(..)
            | Self::Paste { .. }
            | Self::PutBack { .. }
            | Self::Administrator(_) => 1,
            Self::Extract { paths, .. } => paths.len().max(1),
            Self::Compress { sources, .. } => sources.len(),
            Self::ChangeArchive { change, .. } => change.count(),
            Self::Rename(plan) => plan.len(),
            Self::Restore(items) | Self::RestoreOver(items) | Self::Purge(items) => items.len(),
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
                Kind::Move(pairs) | Kind::MovedOver(pairs, _) | Kind::Sorted(pairs, _) => {
                    far(pairs, !undoing.again)
                }
                _ => Vec::new(),
            },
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
            Self::Rename(plan) => drop(rename::run(work, plan)),
            Self::Trash(paths) => {
                let mut throwing = work.trash.throwing();
                let put = |path: &PathBuf| throwing.put(path).map(drop);
                small::each(work, paths, PathBuf::as_path, put);
            }
            Self::Delete(paths) => small::delete(work, paths),
            Self::Restore(items) | Self::RestoreOver(items) => {
                let over = matches!(self, Self::RestoreOver(_));
                let back = |item: &Item| small::restore(work, item, over);
                let done = small::each_of(work, items, |item| &item.original, back);
                let mut ledger = lock(&state.ledger);
                // The trash shows them no more.
                ledger.gone = items
                    .iter()
                    .filter(|item| done.contains(&item.original))
                    .map(|item| item.file.clone())
                    .collect();
                ledger.restored = done;
            }
            Self::Purge(items) => {
                let done = small::each_of(
                    work,
                    items,
                    |item| &item.file,
                    |item| work.trash.purge(item),
                );
                lock(&state.ledger).gone = done;
            }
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
            Self::Undo(undoing) => {
                let done = undo::run(work, undoing).map(|kind| Change {
                    label: undoing.change.label.clone(),
                    kind,
                });
                let mut outcome = self.outcome(&lock(&state.ledger));
                outcome.record = Some(if undoing.again {
                    Record::Redone(done)
                } else {
                    Record::Undone(done)
                });
                return outcome;
            }
        }
        self.outcome(&lock(&state.ledger))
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
        for path in &ledger.gone {
            changed.went(path);
        }
        let came = ledger.restored.iter().chain(&ledger.left_both);
        for path in came.chain(&ledger.touched).chain(&ledger.folders) {
            changed.came(path);
        }
        changed.tidy();
        let landed = ledger.pairs.iter().map(|(_, to)| to);
        let made: Vec<PathBuf> = landed.chain(&ledger.restored).cloned().collect();
        let change = self.kind(ledger).filter(|kind| kind.count() > 0);
        let change = change.map(|kind| Change {
            label: self.label().change(),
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
