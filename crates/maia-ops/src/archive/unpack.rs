//! Unpacking: into a hidden folder beside where it goes, and from there under names that are
//! free, once all of it is there. A failed or refused one leaves half a file, or one of zeros.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use maia_base::Sockets;
use maia_base::files::{may_write, writable};
use maia_base::tool::{NOWHERE, Tool, Tools};
use maia_base::work::lock;

use super::alike;
use super::listing::{Item, Listing};
use super::programs::suits_seven;
use super::{
    Names, Secret, complaint, is_for_seven, is_single, literal, reading, seven, stem, streams,
    unpacker, work_with,
};
use crate::archive::Lock;
use crate::job::outcome::{Locked, Note};
use crate::job::program::Program;
use crate::job::state::State;
use crate::job::{Work, name_of};
use crate::landing;
use crate::place::{Place, folded};
use crate::stage::Stage;

/// The pattern for an item, as its archive has it.
pub(super) fn stored(item: &Item) -> OsString {
    let path = literal(&item.path);
    if item.dot {
        Path::new(".").join(path).into_os_string()
    } else {
        path
    }
}

/// An archive to be unpacked.
#[derive(Clone, Copy, Debug)]
pub(super) struct Packed<'a> {
    pub(super) tools: &'a Tools,
    pub(super) archive: &'a Path,
    pub(super) password: Option<&'a Secret>,
    /// See [`Archives::by_stream`](super::Archives).
    pub(super) by_stream: bool,
}

impl Packed<'_> {
    /// Whether 7z is asked first: with a password it is quicker, or the only one that takes it.
    pub(super) fn starts_with_seven(&self) -> bool {
        self.password.is_some()
            && (self.by_stream || suits_seven(self.archive))
            && seven(self.tools).is_ok()
    }
}

/// Has `program` write the one file there is to the new file `to`.
fn unpack_single(program: Program<'_>, to: &Path) -> io::Result<()> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    let ended = program.output(file).run(|_| false)?;
    if ended.ok {
        Ok(())
    } else {
        Err(complaint(&ended.complaint, None))
    }
}

/// Unpacks `wanted`, folders with all in them, or else everything, into the folder `into`. What
/// is read of the archive counts as bytes done.
pub(super) fn unpack(
    packed: &Packed<'_>,
    state: &State,
    wanted: Option<(&[PathBuf], &Listing)>,
    into: &Path,
) -> io::Result<()> {
    let Packed {
        tools,
        archive,
        password,
        by_stream,
    } = *packed;
    let paths = wanted.map_or(&[][..], |(paths, _)| paths);
    let name = archive.file_name().unwrap_or_default();
    let size = fs::metadata(archive)?.len();
    let from = state.bytes.get().done;
    let program = |tool| Program::new(state, tool).reads(from, size);
    if is_single(archive) {
        let tool = unpacker(tools, archive)?.confined(NOWHERE, Sockets::None);
        return unpack_single(program(tool), &into.join(stem(name)));
    }
    let with_seven = || {
        let mut target = OsString::from("-o");
        target.push(into);
        let tool = seven(tools)?;
        let tool = tool.args(["x", "-bso0", "-bsp0", "-y", "-spd"]).arg(target);
        let tool = tool.arg("--").arg(archive).args(paths);
        let tool = tool.confined([into], Sockets::None);
        let told = password.map(|password| (password, 1));
        work_with(program(tool), state, told).map_err(|error| match password {
            None if error.kind() != io::ErrorKind::Interrupted => Lock::error(None),
            _ => error,
        })
    };
    if packed.starts_with_seven() {
        return with_seven();
    }
    let done = if by_stream {
        streams::unpack(packed, state, wanted, into)
    } else {
        let told = password.map(|password| (password, 1));
        work_with(program(by_name(packed, wanted, into)?), state, told)
    };
    match done {
        Err(error) if is_for_seven(&error) => with_seven(),
        done => done,
    }
}

/// `bsdtar` told to unpack that.
fn by_name(
    packed: &Packed<'_>,
    wanted: Option<(&[PathBuf], &Listing)>,
    into: &Path,
) -> io::Result<Tool> {
    // Whoever is asked for an administrator's rights gets no files of other people's either.
    let tool = reading(packed.tools, packed.password)?
        .args(["--no-same-owner", "--no-same-permissions", "-xvf"])
        .arg(packed.archive)
        .arg("-C")
        .arg(into)
        .confined([into], Sockets::None);
    let Some((paths, listing)) = wanted else {
        return Ok(tool);
    };
    let patterns = paths.iter().map(|path| match listing.get(path) {
        Some(item) => stored(item),
        None => literal(path),
    });
    Names::new(patterns, 0).hand_to(tool.args(["--null", "-T"]))
}

/// What was unpacked at `path` in the folder of `inside`. No link on the way is followed: an
/// archive could have one that leads into the person's own files, which would then be moved away as
/// if unpacked.
pub(super) fn found(inside: &Place, path: &Path) -> io::Result<Place> {
    let mut parts = path.components().map(|part| match part {
        Component::Normal(name) => Ok(name),
        _ => Err(io::Error::from(io::ErrorKind::InvalidFilename)),
    });
    let first = parts.next().ok_or(io::ErrorKind::InvalidFilename)??;
    let mut place = inside.beside(first);
    for part in parts {
        place = place.enter()?.beside(part?);
    }
    Ok(place)
}

/// Unpacks for a job: `paths`, each to its own name in `into`, or everything, which gets a folder
/// named after the archive unless one thing holds it all already.
pub(crate) fn extract(work: &Work<'_>, archive: &Path, paths: &[PathBuf], into: &Path) {
    let state = work.state;
    state.current_path(archive);
    if let Err(error) = extract_all(work, archive, paths, into) {
        trouble(work, archive, &error);
    }
}

/// Notes what went wrong with an archive, and that a password would help, if it would.
pub(super) fn trouble(work: &Work<'_>, archive: &Path, error: &io::Error) {
    if let Some(what) = Lock::of(error) {
        lock(&work.state.ledger).locked = Some(Locked {
            archive: archive.to_path_buf(),
            wrong: what == Lock::WrongPassword,
        });
    }
    work.state.problem(archive, error);
}
/// The name of what is in `folder`, when it is one thing. Looked up there and not in the listing,
/// for which a tar is unpacked once more.
fn only_one(folder: &Path) -> io::Result<Option<PathBuf>> {
    let mut there = fs::read_dir(folder)?;
    let one = there.next().transpose()?;
    let one = one.ok_or_else(|| io::Error::other("There is nothing in it"))?;
    Ok(there.next().is_none().then(|| one.file_name().into()))
}

fn extract_all(work: &Work<'_>, archive: &Path, paths: &[PathBuf], into: &Path) -> io::Result<()> {
    let state = work.state;
    let name = archive.file_name().unwrap_or_default();
    state.bytes.set_total(fs::metadata(archive)?.len());
    let into = Place::new(&into.join(name))?;
    let stage = Stage::new(&into, name)?;
    let all = PathBuf::from(stem(name));
    let folder = stage.path().join(&all);
    fs::create_dir(&folder)?;
    let password = work.archives.password(archive);
    let packed = Packed {
        tools: work.tools,
        archive,
        password: password.as_ref(),
        by_stream: work.archives.by_stream,
    };
    let caseless = stage.is_caseless() && !is_single(archive);
    let listing = if paths.is_empty() && !caseless {
        None
    } else {
        Some(work.archives.list(archive, state.cancel_signal())?)
    };
    let wanted = listing.as_deref().filter(|_| !paths.is_empty());
    unpack(
        &packed,
        state,
        wanted.map(|listing| (paths, listing)),
        &folder,
    )?;
    let mut renamed = HashMap::new();
    if let Some(listing) = listing.as_deref().filter(|_| caseless) {
        let wanted = (listing, (!paths.is_empty()).then_some(paths));
        renamed = alike::set_right(&packed, state, wanted, &folder, &stage)?;
        for path in renamed.keys() {
            state.remark(&archive.join(path), Note::Renamed);
        }
    }
    let land = if paths.is_empty() {
        vec![only_one(&folder)?.map_or_else(
            || (all.clone(), all.clone()),
            |one| (one.clone(), all.join(one)),
        )]
    } else {
        let at = |path: &PathBuf| (path.clone(), all.join(renamed.get(path).unwrap_or(path)));
        paths.iter().map(at).collect()
    };
    let mut landed = HashSet::new();
    for (path, at) in land {
        if state.cancelled() {
            break;
        }
        let known = || at.iter().map(folded).collect::<Vec<_>>();
        if caseless && !landed.insert(known()) {
            // Two folders became one, which went with the first.
            state.item_done();
            continue;
        }
        let name = path.file_name().unwrap_or_default();
        match found(stage.inside(), &at).and_then(|from| land_one(&from, &into, name)) {
            Ok(to) => {
                let pair = (archive.join(&path), to.path());
                lock(&state.ledger).pairs.push(pair);
            }
            Err(error) => state.problem(&archive.join(&path), &error),
        }
        state.item_done();
    }
    Ok(())
}

/// Moves an unpacked thing to where it goes. A folder has to be writable for that, as it holds
/// the way to the folder it is in, and in an archive it may not be.
fn land_one(from: &Place, into: &Place, name: &OsStr) -> io::Result<Place> {
    match landing::beside(from, into, name) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let path = from.path();
            let about = fs::symlink_metadata(&path)?;
            if !about.is_dir() || may_write(&path) {
                return Err(error);
            }
            let rights = about.permissions();
            fs::set_permissions(&path, writable(&rights))?;
            let to = landing::beside(from, into, name)?;
            fs::set_permissions(to.path(), rights)?;
            Ok(to)
        }
        other => other,
    }
}

/// "2 items from photos.zip", or "photos.zip".
pub(crate) fn what(archive: &Path, paths: &[PathBuf]) -> String {
    let archive = name_of(archive);
    if paths.is_empty() {
        archive
    } else {
        format!("{} from {archive}", crate::job::named(paths))
    }
}
