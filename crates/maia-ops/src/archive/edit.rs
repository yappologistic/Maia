//! Changes inside an archive: files added, deleted and renamed, new folders.
//!
//! An archive is never changed where it lies. A new one is made in a hidden folder beside it, by
//! the quickest way there is for the change, and takes its place once whole, by the same steps as
//! any other replacement: the old one goes to the trash, where Undo finds it. One that was locked
//! stays locked the way it was.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::Sockets;
use maia_base::names;
use maia_base::tool::{Tool, Tools};
use maia_base::work;

use super::alike;
use super::lock::{self, Locked};
use super::make::{self, Level, Packing, STAGED, free, pack};
use super::names::{ends_in, is_single};
use super::programs::{Secret, presser};
use super::{Listing, Lock, available, complaint, gather, own, run, seven, unpack, work_with};
use crate::copy::{Copier, Piece, Purpose};
use crate::job::program::Program;
use crate::job::{Label, Verb, Work, name_of, named};
use crate::landing::Old;
use crate::place::{Place, valid};
use crate::remove;
use crate::renew::Renewal;
use crate::stage::Stage;
use crate::sys::archives::{IS_OWN, LONGEST_COMMAND};

/// A change inside an archive. Paths are inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Puts files from the disk into it.
    Add {
        /// Which.
        sources: Vec<PathBuf>,
        /// Into this folder; the empty path is the top.
        into: PathBuf,
        /// What has the name of one of them gives way to it, but a folder is merged into. If not,
        /// the new one gets a free name.
        replace: bool,
    },
    /// Deletes things, folders with all in them.
    Delete(Vec<PathBuf>),
    /// Gives things other names in their folder.
    Rename(Vec<(PathBuf, OsString)>),
    /// Makes something empty.
    Make {
        /// Where.
        at: PathBuf,
        /// A folder, or else a file.
        folder: bool,
    },
}

impl Change {
    /// How many things it is about.
    pub(crate) fn count(&self) -> usize {
        match self {
            Self::Add { sources, .. } => sources.len(),
            Self::Delete(paths) => paths.len(),
            Self::Rename(pairs) => pairs.len(),
            Self::Make { .. } => 1,
        }
    }

    /// What it does, for the person: "Copying 2 items into photos.zip".
    pub(crate) fn label(&self, archive: &Path) -> Label {
        let verb = match self {
            Self::Add { .. } => Verb::Copy,
            Self::Delete(_) => Verb::Delete,
            Self::Rename(_) => Verb::Rename,
            Self::Make { .. } => Verb::Create,
        };
        Label::new(verb, self.what(archive))
    }

    /// What it is about: "2 items into photos.zip".
    fn what(&self, archive: &Path) -> String {
        let archive = name_of(archive);
        match self {
            Self::Add { sources, .. } => format!("{} into {archive}", named(sources)),
            Self::Delete(paths) => format!("{} from {archive}", named(paths)),
            Self::Rename(pairs) => match pairs.as_slice() {
                [(from, to)] => {
                    let to = names::shown(to);
                    format!("{} to {to} in {archive}", name_of(from))
                }
                _ => format!("{} in {archive}", named(pairs.iter().map(|(from, _)| from))),
            },
            Self::Make { at, .. } => format!("{} in {archive}", name_of(at)),
        }
    }
}

/// The kinds of archive that can be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Zip,
    Seven,
    Tar,
}

fn shape(archive: &Path) -> Result<Shape, String> {
    const TARS: [&[u8]; 10] = [
        b".tar",
        b".tar.gz",
        b".tgz",
        b".tar.bz2",
        b".tbz2",
        b".tbz",
        b".tar.xz",
        b".txz",
        b".tar.zst",
        b".tzst",
    ];
    let name = archive.file_name().unwrap_or_default();
    if ends_in(name, &[b".zip", b".cbz"]) {
        return Ok(Shape::Zip);
    }
    if ends_in(name, &[b".7z"]) {
        return Ok(Shape::Seven);
    }
    if ends_in(name, &TARS) {
        return Ok(Shape::Tar);
    }
    let name = name.to_string_lossy();
    if is_single(name.as_ref()) {
        return Err(format!(
            "“{}” is one compressed file: extract it to change it",
            names::shown(name.as_ref())
        ));
    }
    let kind = Path::new(name.as_ref()).extension().unwrap_or_default();
    let kind = kind.to_string_lossy().to_uppercase();
    Err(format!(
        "{kind} archives can only be read here: extract it to change it"
    ))
}

/// Whether what is in this archive can be changed, by its name alone; if not, why.
pub fn can_change(archive: &Path, tools: &Tools) -> Result<(), String> {
    can_be_changed(archive, tools, IS_OWN)
}

/// The same where archives are written here when `is_own`.
fn can_be_changed(archive: &Path, tools: &Tools, is_own: bool) -> Result<(), String> {
    if !is_own && !available(tools) {
        return Err("Changing archives needs bsdtar".into());
    }
    let needs = match shape(archive)? {
        Shape::Seven if is_own => seven(tools).err(),
        Shape::Tar if is_own => {
            let making = make::Making::of(archive.file_name().unwrap_or_default());
            let program = making.filter.map(|(_, program)| program);
            let program = program.filter(|program| *program != "gzip");
            program.and_then(|program| presser(tools, program, 6).err())
        }
        _ => None,
    };
    needs.map_or(Ok(()), |needs| Err(needs.to_string()))
}

/// Why something at `path` in the archive cannot have the name `name`, if it cannot.
pub fn name_problem(listing: &Listing, folder: &Path, name: &OsStr) -> Option<String> {
    let shown = names::shown(name);
    if valid(name).is_err() {
        return Some(format!("“{shown}” can't be a name"));
    }
    let taken = listing.get(&folder.join(name)).is_some();
    taken.then(|| format!("There is a “{shown}” there already"))
}

/// Makes a change for a job.
pub(crate) fn change(work: &Work<'_>, archive: &Path, change: &Change) {
    work.state.current_path(archive);
    match make(work, archive, change) {
        Ok(old) => {
            let mut ledger = work::lock(&work.state.ledger);
            ledger.touched.push(archive.to_path_buf());
            if let Old::Trashed(item) = old {
                ledger.replaced.push(item.original);
            }
            drop(ledger);
            work.state.items.set_done(work.state.items.get().total);
        }
        Err(error) => unpack::trouble(work, archive, &error),
    }
}

fn make(work: &Work<'_>, archive: &Path, change: &Change) -> io::Result<Old> {
    can_be_changed(archive, work.tools, work.archives.is_own).map_err(io::Error::other)?;
    let renewal = Renewal::of(archive)?;
    let real = renewal.path();
    let cancel = work.state.cancel_signal();
    let listing = work.archives.list(archive, cancel)?;
    check(change, &listing)?;
    let shape = shape(archive).map_err(io::Error::other)?;
    let password = work.archives.password(archive);
    let password = password.as_ref();
    let (locked, probe) = lock::of(real, shape, work.tools, password, cancel)?;
    if locked != Locked::No && password.is_none() {
        return Err(Lock::error(None));
    }
    let is_own = work.archives.is_own && locked == Locked::No && shape != Shape::Seven;
    let target = &renewal.target;
    let stage = Stage::new(target, STAGED.as_ref())?;
    let making = Making {
        work,
        archive: real,
        // Its own name also says of what kind it is.
        part: stage.place(target.name()),
        stage: &stage,
        size: renewal.size(),
        shape,
        is_own: is_own && own::is_known(real)?,
        listing: &listing,
        locked,
        probe,
        password,
    };
    making.make(change)?;
    renewal.finish(&making.part, work)
}

/// Whether what the change is about is there, and what it makes is not.
fn check(change: &Change, listing: &Listing) -> io::Result<()> {
    let wrong = |text: String| Err(io::Error::other(text));
    let missing = |path: &Path| wrong(format!("{} isn't in it", names::shown(path)));
    let folder = |path: &Path| path.parent().unwrap_or(Path::new("")).to_path_buf();
    match change {
        Change::Delete(paths) => match paths.iter().find(|path| listing.get(path).is_none()) {
            Some(path) => missing(path),
            None => Ok(()),
        },
        Change::Rename(pairs) => {
            let mut new = HashSet::new();
            for (from, to) in pairs {
                if listing.get(from).is_none() {
                    return missing(from);
                }
                if let Some(problem) = name_problem(listing, &folder(from), to) {
                    return wrong(problem);
                }
                if !new.insert(from.with_file_name(to)) {
                    let to = names::shown(to);
                    return wrong(format!("Two things can't both be “{to}”"));
                }
            }
            Ok(())
        }
        Change::Make { at, .. } => {
            let name = at.file_name().unwrap_or_default();
            let problem = name_problem(listing, &folder(at), name);
            problem.map_or(Ok(()), wrong)
        }
        Change::Add { into, .. } if !listing.is_folder(into) => {
            wrong(format!("No folder {} in it", names::shown(into)))
        }
        Change::Add { .. } => Ok(()),
    }
}

/// The new archive being made.
struct Making<'a> {
    work: &'a Work<'a>,
    archive: &'a Path,
    part: Place,
    stage: &'a Stage,
    size: u64,
    shape: Shape,
    /// The new one is written here, thing by thing.
    is_own: bool,
    listing: &'a Listing,
    locked: Locked,
    /// A locked file to try the password on.
    probe: Option<OsString>,
    password: Option<&'a Secret>,
}

impl Making<'_> {
    fn make(&self, change: &Change) -> io::Result<()> {
        let added = match change {
            Change::Add { sources, .. } => gather::bytes_of(self.work, sources),
            _ => 0,
        };
        // What it brings, where it will be in the archive.
        let brought = self.stage.path().join("new");
        fs::create_dir(&brought)?;
        self.bring(change, &brought)?;
        let new = paths_below(&brought)?;
        let gone = match change {
            Change::Delete(paths) => paths.clone(),
            _ => self.in_the_way(&new),
        };
        if self.suits_seven(change, &new, &gone) && self.by_seven(change, &brought, added)? {
            return Ok(());
        }
        let renamed = match change {
            Change::Rename(pairs) => pairs.as_slice(),
            _ => &[],
        };
        if self.can_stream(&gone) && (self.is_own || renamed.is_empty()) {
            return self.stream(&brought, &gone, renamed, added);
        }
        self.anew(change, &brought, added)
    }

    /// Lays out what the change brings.
    fn bring(&self, change: &Change, brought: &Path) -> io::Result<()> {
        match change {
            Change::Add {
                sources,
                into,
                replace,
            } => {
                let folder = brought.join(into);
                fs::create_dir_all(&folder)?;
                let mut used = HashSet::new();
                for source in sources {
                    let name = source.file_name().unwrap_or_default();
                    let there = |name: &OsStr| self.listing.get(&into.join(name)).is_some();
                    let name = free(name, |name| {
                        used.contains(name) || (!replace && there(name))
                    });
                    let laid = gather::lay(self.work, source, &folder.join(&name));
                    laid.map_err(|failure| failure.said())?;
                    used.insert(name);
                }
                Ok(())
            }
            Change::Make { at, folder } => {
                let at = brought.join(at);
                fs::create_dir_all(at.parent().unwrap_or(brought))?;
                if *folder {
                    fs::create_dir(at)
                } else {
                    fs::File::create_new(at).map(drop)
                }
            }
            Change::Delete(_) | Change::Rename(_) => Ok(()),
        }
    }

    /// What in the archive gives way to `new` things; a folder does not to a folder.
    fn in_the_way(&self, new: &[(PathBuf, bool)]) -> Vec<PathBuf> {
        let taken = |(path, folder): &&(PathBuf, bool)| {
            let there = self.listing.get(path);
            there.is_some_and(|there| !(there.folder && *folder))
        };
        new.iter()
            .filter(taken)
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// Whether 7z can do it to a copy of the archive, which leaves all else in it as it is.
    fn suits_seven(&self, change: &Change, new: &[(PathBuf, bool)], gone: &[PathBuf]) -> bool {
        let paths = match change {
            Change::Rename(_) => self.listing.all().len(),
            Change::Delete(paths) => paths.len(),
            Change::Add { .. } | Change::Make { .. } => 0,
        };
        let longest = self
            .listing
            .all()
            .iter()
            .map(|item| item.path.as_os_str().len());
        let changes_kind = || {
            let folders: HashMap<_, _> = new.iter().map(|(path, folder)| (path, *folder)).collect();
            gone.iter().any(|path| {
                let was = self.listing.get(path).is_some_and(|item| item.folder);
                folders.get(path).is_some_and(|folder| *folder != was)
            })
        };
        self.shape != Shape::Tar
            && !self.is_own
            && seven(self.work.tools).is_ok()
            // Stored as "./name", it would not find them.
            && !self.listing.all().iter().any(|item| item.dot)
            // Some versions rename one so that its password no longer opens it.
            && !(self.locked == Locked::ZipCrypto && matches!(change, Change::Rename(_)))
            && 2 * paths * longest.max().unwrap_or(0) < LONGEST_COMMAND
            && !changes_kind()
    }

    fn kind_for_seven(&self) -> &'static [&'static str] {
        if self.shape == Shape::Zip {
            make::ZIP
        } else {
            make::SEVEN
        }
    }

    /// Has 7z change a copy. False when it cannot do this one: a zip written in one go, as
    /// bsdtar does, it does not rename in.
    fn by_seven(&self, change: &Change, brought: &Path, added: u64) -> io::Result<bool> {
        let state = self.work.state;
        self.try_password()?;
        state.bytes.set_total(2 * self.size + added);
        let copier = Copier::new(state, Purpose::Copy, false, 1);
        let piece = Piece {
            from: Place::new(self.archive)?,
            what: None,
            to: self.part.clone(),
            merge: false,
        };
        copier.copy(&piece).map_err(|failure| failure.said())?;
        let command = |name: &str, more: &[&str]| -> io::Result<Tool> {
            let tool = seven(self.work.tools)?.args([name, "-bso0", "-bsp0", "-y", "-spd"]);
            let tool = tool.args(self.kind_for_seven()).args(more);
            let tool = tool.confined([self.part.folder_path()], Sockets::None);
            Ok(tool
                .args(self.locked.args())
                .arg("--")
                .arg(self.part.path()))
        };
        let tool = match change {
            Change::Add { .. } | Change::Make { .. } => {
                // What is there gives way to what comes, whichever is newer.
                let tool = command("a", &["-snl", "-up1q1r2x2y2z2w2"])?;
                tool.args(gather::names_in(brought)?).within(brought)
            }
            Change::Delete(paths) => command("d", &[])?.args(paths),
            Change::Rename(pairs) => {
                let pairs = self.renamed(pairs);
                command("rn", &[])?.args(pairs.into_iter().flat_map(|(from, to)| [from, to]))
            }
        };
        let told = self.password.filter(|_| self.locked != Locked::No);
        let program = Program::new(state, tool).reads(self.size, self.size + added);
        match work_with(program, state, told.map(|password| (password, 4))) {
            Ok(()) => Ok(true),
            Err(error)
                if matches!(change, Change::Rename(_))
                    && self.shape == Shape::Zip
                    && !state.cancelled()
                    && Lock::of(&error).is_none() =>
            {
                remove::ours(&self.part)?;
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// A wrong password would lock what is added with it, so it is tried on something first.
    fn try_password(&self) -> io::Result<()> {
        let (Some(probe), Some(_)) = (&self.probe, self.password) else {
            return Ok(());
        };
        let tool = seven(self.work.tools)?
            .args(["t", "-bso0", "-bsp0", "-spd"])
            .args(self.kind_for_seven())
            .arg("--")
            .arg(self.archive)
            .arg(probe);
        let answer = run(
            tool,
            self.password,
            1 << 20,
            self.work.state.cancel_signal(),
        )?;
        if answer.ok() {
            Ok(())
        } else {
            Err(complaint(&answer.complaint, self.password))
        }
    }

    /// Everything that gets another path, as 7z has to be told of each.
    fn renamed(&self, pairs: &[(PathBuf, OsString)]) -> Vec<(PathBuf, PathBuf)> {
        let new: HashMap<&Path, &OsString> = pairs
            .iter()
            .map(|(from, to)| (from.as_path(), to))
            .collect();
        let items = self.listing.all().iter();
        let renamed = items.filter_map(|item| {
            let above = item
                .path
                .ancestors()
                .find(|above| new.contains_key(above))?;
            let rest = item.path.strip_prefix(above).ok()?;
            let mut to = above.with_file_name(new.get(above)?);
            // Not joined when there is nothing to: that would add a slash.
            if !rest.as_os_str().is_empty() {
                to.push(rest);
            }
            Some((item.path.clone(), to))
        });
        renamed.collect()
    }

    /// Whether the archive can be read into a new one without `gone`, which needs no room for its
    /// files and keeps their owners and dates.
    fn can_stream(&self, gone: &[PathBuf]) -> bool {
        let lines = gone.iter().all(|path| {
            let path = path.as_os_str().as_encoded_bytes();
            !path.contains(&b'\n') && !path.contains(&b'\r')
        });
        let gone: HashSet<&Path> = gone.iter().map(PathBuf::as_path).collect();
        let goes = |path: &Path| path.ancestors().any(|above| gone.contains(above));
        // One whose bytes are stored with a file that goes would lose them.
        let orphan = self.listing.all().iter().any(|item| {
            item.same_as.as_ref().is_some_and(|other| goes(other)) && !goes(&item.path)
        });
        // Only unpacking says that a 7z is locked when there is no 7z to look.
        let is_open = self.shape != Shape::Seven && self.locked == Locked::No;
        is_open && self.is_own == self.work.archives.is_own && (lines || self.is_own) && !orphan
    }

    fn stream(
        &self,
        brought: &Path,
        gone: &[PathBuf],
        renamed: &[(PathBuf, OsString)],
        added: u64,
    ) -> io::Result<()> {
        let bytes = &self.work.state.bytes;
        let names = gather::names_in(brought)?;
        let packing = |names, along, bytes| Packing {
            folder: brought,
            names,
            along: Some(along),
            renamed,
            level: Level::Normal,
            locked: Locked::No,
            password: None,
            bytes,
        };
        bytes.set_total(self.size + added);
        let part = self.part.path();
        if gone.is_empty() || names.is_empty() || self.is_own {
            let packing = packing(&names, (self.archive, gone), self.size + added);
            return pack(self.work, &part, &packing);
        }
        // bsdtar leaves out what goes also from what comes, so that is another run.
        let kept = self.stage.path().join("kept.tar");
        pack(
            self.work,
            &kept,
            &packing(&[], (self.archive, gone), self.size),
        )?;
        let more = fs::metadata(&kept)?.len();
        bytes.add_total(more);
        pack(
            self.work,
            &part,
            &packing(&names, (&kept, &[]), more + added),
        )
    }

    /// Unpacks all of it, makes the change there, and packs it again the way it was.
    fn anew(&self, change: &Change, brought: &Path, added: u64) -> io::Result<()> {
        let (work, state) = (self.work, self.work.state);
        let sizes = self.listing.all().iter().filter_map(|item| item.size);
        let inside: u64 = sizes.fold(0, u64::saturating_add);
        state
            .bytes
            .set_total((self.size + added).saturating_add(inside));
        state.bytes.set_done(0);
        let all = self.stage.path().join("all");
        fs::create_dir(&all)?;
        let packed = unpack::Packed {
            tools: work.tools,
            archive: self.archive,
            password: self.password,
            is_own: work.archives.is_own,
        };
        unpack::unpack(&packed, state, None, &all)?;
        if self.stage.is_caseless()
            && let Some(lost) = alike::groups(self.listing, None)
                .first()
                .and_then(|all| all.last())
        {
            return Err(gather::alike(lost));
        }
        let place = self.stage.place("all").enter()?;
        let at = |path: &Path| unpack::found(&place, path);
        // What this disk could not take would be gone from the new one.
        for item in self.listing.all() {
            if at(&item.path).and_then(|at| at.look()).is_err() {
                let name = item.path.display();
                return Err(io::Error::other(format!("“{name}” can't be kept here")));
            }
        }
        match change {
            Change::Delete(paths) => {
                for path in paths {
                    remove::ours(&at(path)?)?;
                }
            }
            Change::Rename(pairs) => {
                for (from, to) in pairs {
                    let from = at(from)?;
                    from.move_to(&from.beside(to))?;
                }
            }
            Change::Add { .. } | Change::Make { .. } => {
                for name in gather::names_in(brought)? {
                    let laid = gather::lay(work, &brought.join(&name), &all.join(&name));
                    laid.map_err(|failure| failure.said())?;
                }
            }
        }
        state.check()?;
        let packing = Packing {
            folder: &all,
            names: &gather::names_in(&all)?,
            along: None,
            renamed: &[],
            level: Level::Normal,
            locked: self.locked,
            password: self.password,
            bytes: inside.saturating_add(added),
        };
        pack(work, &self.part.path(), &packing)
    }
}

/// Every path below `folder`, and whether it is a folder.
fn paths_below(folder: &Path) -> io::Result<Vec<(PathBuf, bool)>> {
    let mut paths = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(at) = folders.pop() {
        for entry in fs::read_dir(folder.join(&at))? {
            let entry = entry?;
            let path = at.join(entry.file_name());
            let is_folder = entry.file_type()?.is_dir();
            if is_folder {
                folders.push(path.clone());
            }
            paths.push((path, is_folder));
        }
    }
    Ok(paths)
}
