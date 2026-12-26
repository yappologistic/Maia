//! Bringing things into a folder, wherever they are and wherever that is: on the disk, in an
//! archive, or the trash.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use maia_base::say;
use maia_base::tool::Tools;
use maia_ops::archive::{self, Change};
use maia_ops::{Conflict, Task, Transfer, destination};
use maia_ui::icons;

use super::common::name;
use crate::app::App;
use crate::ask::Ask;
use crate::jobs::Began;

/// How things come into a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// They are there and no longer where they were.
    Move,
    /// They are in both places.
    Copy,
    /// They stay, and links to them are there.
    Link,
}

impl Way {
    /// "Move", for what will happen.
    pub fn verb(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Copy => "Copy",
            Self::Link => "Link",
        }
    }
}

/// Things that are to go into a folder, before it is known whether they can.
pub struct Order {
    /// What they are.
    pub sources: Vec<PathBuf>,
    /// The folder.
    pub into: PathBuf,
    /// How they come there.
    pub how: How,
    /// When it was asked for.
    pub began: Began,
    /// What else is done once nothing speaks against it.
    pub goes: Box<dyn FnOnce(&mut App)>,
}

/// How the things of an [`Order`] come into their folder.
#[derive(Clone, Debug)]
pub enum How {
    /// Copied or moved.
    Transfer {
        /// They go from where they are.
        moving: bool,
        /// What is done about names that are taken.
        otherwise: Conflict,
    },
    /// As links, under their own names when `plain`.
    Link {
        /// Keep the name, where it is free.
        plain: bool,
    },
}

impl How {
    fn is_moving(&self) -> bool {
        matches!(self, Self::Transfer { moving: true, .. })
    }
}

/// What the disk says to an order.
enum Found {
    /// It cannot be done, for this reason.
    Refused(String),
    /// The folder is one in this archive.
    Into(PathBuf, PathBuf),
    /// Some come out of these archives.
    OutOf(BTreeMap<PathBuf, Vec<PathBuf>>),
    /// All of it is on the disk.
    Plain,
}

/// Orders whose disks are being asked, the first first.
#[derive(Default)]
pub struct Orders {
    last: u64,
    waiting: Vec<Waiting>,
}

type Then = Box<dyn FnOnce(&mut App)>;

struct Waiting {
    number: u64,
    sources: HashSet<PathBuf>,
    into: PathBuf,
    /// What to do, once the disk has answered.
    then: Option<Then>,
}

impl Waiting {
    /// Whether one of the two could change what the other finds, or where it leaves things.
    fn meets(&self, other: &Self) -> bool {
        let near = |one: &Path, other: &Path| one.starts_with(other) || other.starts_with(one);
        let takes = |one: &Self, other: &Self| one.sources.iter().any(|it| near(it, &other.into));
        near(&self.into, &other.into)
            || takes(self, other)
            || takes(other, self)
            || !self.sources.is_disjoint(&other.sources)
    }
}

/// Asks the disk what becomes of `sources` that are to go into `into`.
fn look(sources: &[PathBuf], into: &Path, how: &How, trash: &Path, tools: &Tools) -> Found {
    if let How::Transfer { moving, .. } = *how {
        if (into.is_file() || !into.exists())
            && let Some((archive, folder)) = archive::split(into)
        {
            return match why_not_packed(sources, &archive, tools) {
                Some(why) => Found::Refused(why),
                None => Found::Into(archive, folder),
            };
        }
        let packed = |path: &PathBuf| !path.exists() && archive::split(path).is_some();
        if sources.iter().any(packed) {
            return Found::OutOf(archive::group(sources));
        }
        return refused(sources, into, moving, trash);
    }
    refused(sources, into, false, trash)
}

fn refused(sources: &[PathBuf], into: &Path, moving: bool, trash: &Path) -> Found {
    destination::refusal(sources, into, moving, trash).map_or(Found::Plain, Found::Refused)
}

/// Why `sources` cannot go into `archive`.
fn why_not_packed(sources: &[PathBuf], archive: &Path, tools: &Tools) -> Option<String> {
    if let Err(why) = archive::can_change(archive, tools) {
        return Some(why);
    }
    if sources.iter().any(|source| !source.exists()) {
        let within = sources.iter().all(|source| source.starts_with(archive));
        let why = if within {
            "Extract things first to move them inside an archive"
        } else {
            "Extract things first to put them into another archive"
        };
        return Some(why.into());
    }
    let is_inside = sources.iter().any(|source| archive.starts_with(source));
    is_inside.then(|| "An archive can't go inside itself".into())
}

impl App {
    /// Brings `paths` into the folder `into`. Names that are taken are asked about.
    pub fn bring(&mut self, paths: Vec<PathBuf>, into: PathBuf, way: Way) {
        self.bring_and(paths, into, way, |_| {});
    }

    /// The same, and does `goes` once nothing speaks against it.
    pub fn bring_and(
        &mut self,
        paths: Vec<PathBuf>,
        into: PathBuf,
        way: Way,
        goes: impl FnOnce(&mut Self) + 'static,
    ) {
        if paths.is_empty() {
            return;
        }
        let is_trash = destination::is_trash(&into, &self.engines.around.trash);
        if way == Way::Move && is_trash {
            goes(self);
            return self.trash(paths);
        }
        // A copy into the trash is refused, not done as something else: the originals would be gone.
        let how = match way {
            Way::Move | Way::Copy => How::Transfer {
                moving: way == Way::Move,
                otherwise: Conflict::Ask,
            },
            Way::Link => How::Link { plain: true },
        };
        self.order(Order {
            sources: paths,
            into,
            how,
            began: self.begins(),
            goes: Box::new(goes),
        });
    }

    /// Makes links to `targets` in `into`, under their own names when `plain`.
    pub fn link(&mut self, targets: Vec<PathBuf>, into: PathBuf, plain: bool) {
        self.order(Order {
            sources: targets,
            into,
            how: How::Link { plain },
            began: self.begins(),
            goes: Box::new(|_| {}),
        });
    }

    /// Does what `order` says, or says why not, once the disks have been asked. Orders for the
    /// same things or folders are done one after the other, as they came; others do not wait for
    /// a disk that is none of theirs.
    pub fn order(&mut self, order: Order) {
        let orders = &mut self.files.orders;
        orders.last += 1;
        let number = orders.last;
        orders.waiting.push(Waiting {
            number,
            sources: order.sources.iter().cloned().collect(),
            into: order.into.clone(),
            then: None,
        });
        let (sources, into, how) = (order.sources.clone(), order.into.clone(), order.how.clone());
        let around = &self.engines.around;
        let (trash, tools) = (around.trash.clone(), around.tools.clone());
        self.later(
            move || look(&sources, &into, &how, &trash, &tools),
            move |app, found, _| {
                let mut waiting = app.files.orders.waiting.iter_mut();
                if let Some(waiting) = waiting.find(|it| it.number == number) {
                    waiting.then = Some(Box::new(move |app| app.carry_out(order, found)));
                }
                app.next_orders();
            },
        );
    }

    /// Does the orders whose disks have answered and that wait for none before them.
    fn next_orders(&mut self) {
        loop {
            let waiting = &mut self.files.orders.waiting;
            let next = (0..waiting.len()).find(|at| {
                let (before, rest) = waiting.split_at(*at);
                rest.first()
                    .is_some_and(|it| it.then.is_some() && !before.iter().any(|one| one.meets(it)))
            });
            let Some(then) = next.and_then(|at| waiting.remove(at).then) else {
                return;
            };
            then(self);
        }
    }

    fn carry_out(&mut self, order: Order, found: Found) {
        let Order {
            sources,
            into,
            how,
            began,
            goes,
        } = order;
        if let Found::Refused(why) = found {
            return self.notices.complain(why);
        }
        goes(self);
        let what = say::count(sources.len(), "item", "items");
        let to = self.name_of_path(&into);
        let (task, done) = match (found, how) {
            (Found::Into(archive, folder), how) => {
                return self.pack_into(sources, archive, folder, how.is_moving());
            }
            (Found::OutOf(archives), _) => {
                for (archive, paths) in archives {
                    self.unpack(began.clone(), archive, paths, into.clone());
                }
                return;
            }
            (_, How::Link { plain }) => {
                let done = format!("Linked {what} in {to}");
                let task = Task::Link {
                    targets: sources,
                    into,
                    plain,
                };
                (task, done)
            }
            (_, How::Transfer { moving, otherwise }) => {
                self.saved.note_destination(&into);
                self.keep_saved();
                let transfer = Transfer {
                    sources,
                    into,
                    decided: HashMap::default(),
                    otherwise,
                };
                if moving {
                    (Task::Move(transfer), format!("Moved {what} to {to}"))
                } else {
                    (Task::Copy(transfer), format!("Copied {what} to {to}"))
                }
            }
        };
        self.start_from(began, task, Some(done), false);
    }

    fn unpack(&mut self, began: Began, archive: PathBuf, paths: Vec<PathBuf>, into: PathBuf) {
        let what = say::count(paths.len(), "item", "items");
        let done = format!("Extracted {what} to {}", self.name_of_path(&into));
        let task = Task::Extract {
            archive,
            paths,
            into,
        };
        self.start_from(began, task, Some(done), false);
    }

    fn pack_into(&mut self, sources: Vec<PathBuf>, archive: PathBuf, into: PathBuf, moving: bool) {
        let there = self.engines.archives.listed(&archive);
        let taken: Vec<PathBuf> = sources
            .iter()
            .filter(|source| {
                let at = source.file_name().map(|name| into.join(name));
                at.zip(there.as_ref())
                    .is_some_and(|(at, there)| there.get(&at).is_some())
            })
            .cloned()
            .collect();
        if taken.is_empty() {
            return self.add_to_archive(sources, archive, into, false, moving);
        }
        let title = match taken.as_slice() {
            [one] => format!("“{}” is in the archive already", name(one)),
            many => format!("{} names are in the archive already", many.len()),
        };
        let about = "Keep Both gives what comes a free name. Either way the archive as it is now goes \
                     to the trash, where Undo finds it.";
        let (keep, replace) = (
            (sources.clone(), archive.clone(), into.clone()),
            (sources, archive, into),
        );
        let ask = Ask::new(&icons::ARCHIVE, title, about)
            .about(taken)
            .answer("Replace", move |app, _| {
                let (sources, archive, into) = replace.clone();
                app.add_to_archive(sources, archive, into, true, moving);
            })
            .answer("Keep Both", move |app, _| {
                let (sources, archive, into) = keep.clone();
                app.add_to_archive(sources, archive, into, false, moving);
            });
        self.show_next(ask);
    }

    fn add_to_archive(
        &mut self,
        sources: Vec<PathBuf>,
        archive: PathBuf,
        into: PathBuf,
        replace: bool,
        moving: bool,
    ) {
        let what = say::count(sources.len(), "item", "items");
        let into_it = format!("Copied {what} into {}", name(&archive));
        let done = if moving {
            format!("{into_it}. The originals are still there")
        } else {
            into_it
        };
        let change = Change::Add {
            sources,
            into,
            replace,
        };
        self.start(Task::ChangeArchive { archive, change }, Some(done));
    }
}
