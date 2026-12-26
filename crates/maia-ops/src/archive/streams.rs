//! Archives for a bsdtar that takes and prints only the names that the language of the person has
//! letters for. It is told none: an archive goes in as a stream and comes out as a tar, or a tar
//! goes in and an archive comes out, and the files on the disk are read and written here.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufWriter, PipeReader, PipeWriter, Read, Write};
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::Builder;
use std::time::SystemTime;

use maia_base::Sockets;
use maia_base::folder::{About, Folder, Kind as What};
use maia_base::names::from_bytes;
use maia_base::tool::NOWHERE;
use maia_base::work::Cancel;

use super::listing::{self, Item, Listing, inside};
use super::make::{Making, Packing};
use super::programs::{Lock, bsdtar, complaint, missing, reading};
use super::tar::{self, Entry, Kind, Reader};
use super::unpack::{Packed, found, stored};
use super::{LONGEST_LISTING, answer_or, contents, run};
use crate::copy::Failure;
use crate::job::Work;
use crate::job::program::{Program, Said};
use crate::job::state::State;
use crate::place::Place;
use crate::sys::archives;

/// What a list of things that are wanted may take of a command line, which has 32 000 letters on
/// Windows. Without one all is read, and what is not wanted let go.
const MOST_ASKED: usize = 16_000;
const CHUNK: usize = 256 << 10;

/// Has a program make a tar of `packed`, and `take` read it meanwhile. It holds at least what is
/// asked for with `only`.
fn unpacked<T>(
    packed: &Packed<'_>,
    state: &State,
    only: &[OsString],
    take: impl FnOnce(&mut Reader<PipeReader>) -> io::Result<T>,
) -> io::Result<T> {
    let archive = File::open(packed.archive)?;
    let size = archive.metadata()?.len();
    let mut tool = bsdtar(packed.tools)?.args(["-cf", "-", "--format", "pax"]);
    if let Some(contents) = contents::of(packed.archive)? {
        if contents::entries(&contents).any(contents::Entry::is_locked) {
            return Err(Lock::error(None));
        }
        if contents::is_text(&contents) {
            tool = tool.args(["--options", "hdrcharset=UTF-8"]);
        }
    }
    if only.iter().map(|it| it.len() + 12).sum::<usize>() < MOST_ASKED {
        for pattern in only {
            tool = tool.arg("--include").arg(roughly(pattern));
        }
    }
    let tool = tool.arg("@-").confined(NOWHERE, Sockets::None);
    let (from, to) = io::pipe()?;
    let from_done = state.bytes.get().done;
    let program = Program::new(state, tool).input(archive).output(to);
    let program = program.reads(from_done, size);
    let done = together(program, io::ErrorKind::UnexpectedEof, || {
        take(&mut Reader::new(from))
    });
    match done {
        Err(error) if error.kind() == io::ErrorKind::Other && Lock::of(&error).is_none() => {
            Err(why(packed, state).unwrap_or(error))
        }
        done => done,
    }
}

/// What is wrong with an archive in bsdtar's own words, which it has only when it unpacks one.
fn why(packed: &Packed<'_>, state: &State) -> Option<io::Error> {
    let tool = reading(packed.tools, None).ok()?.args(["-xOf", "-"]);
    let tool = tool.confined(NOWHERE, Sockets::None);
    let archive = File::open(packed.archive).ok()?;
    let program = Program::new(state, tool).input(archive);
    let ended = program.output(Stdio::null()).run(|_| false);
    let ended = ended.ok().filter(|ended| !ended.ok)?;
    Some(complaint(&ended.complaint, None))
}

/// `pattern` for more than it says, so that it is in letters that every language has.
fn roughly(pattern: &OsStr) -> OsString {
    let mut rough = Vec::with_capacity(pattern.len());
    for &byte in pattern.as_encoded_bytes() {
        if byte.is_ascii() {
            rough.push(byte);
        } else if rough.last() != Some(&b'*') {
            rough.push(b'*');
        }
    }
    from_bytes(rough)
}

/// Runs `program` and does `work` with the other end of its pipe. When the program ends too soon,
/// which is `cut_off` to the work, the program knows why.
fn together<T>(
    program: Program<'_>,
    cut_off: io::ErrorKind,
    work: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let (stop, asked) = (Cancel::new(), AtomicBool::new(false));
    let program = program.ended_by(&stop);
    let hear = |said: Said<'_>| {
        let (Said::Out(line) | Said::Complaint(line) | Said::Begun(line)) = said;
        if line.starts_with(tar::ASKS) {
            asked.store(true, Ordering::Relaxed);
            stop.cancel();
        }
        false
    };
    let (done, ended) = std::thread::scope(|scope| {
        let program = Builder::new().spawn_scoped(scope, || program.run(hear))?;
        let done = work();
        if done.as_ref().is_err_and(|error| error.kind() != cut_off) {
            stop.cancel();
        }
        let ended = program.join();
        let ended = ended.unwrap_or_else(|panic| resume_unwind(panic));
        io::Result::Ok((done, ended))
    })?;
    if asked.into_inner() {
        return Err(Lock::error(None));
    }
    match (done, ended) {
        (Err(error), _) if error.kind() != cut_off => Err(error),
        (done, Ok(ended)) if ended.ok => done,
        (_, Ok(ended)) => Err(complaint(&ended.complaint, None)),
        (_, Err(error)) => Err(error),
    }
}

/// What is in an archive. A password would tell no more.
pub(super) fn list(packed: &Packed<'_>, cancel: &Cancel) -> io::Result<Listing> {
    if let Some(contents) = contents::of(packed.archive)?
        && contents::is_text(&contents)
    {
        return Ok(Listing::new(
            contents::entries(&contents).filter_map(listed).collect(),
        ));
    }
    // To print it takes no longer than to look where it says what is in it, but the letters and the
    // months are those of the person.
    let tool = reading(packed.tools, None)?.args(["-tvf", "-"]);
    let tool = tool.input_file(File::open(packed.archive)?);
    let printed = answer_or(run(tool, None, LONGEST_LISTING, cancel)?, None)?;
    if let Some(listing) = listing::of_plain(&printed, SystemTime::now()) {
        return Ok(listing);
    }
    let state = State::cancelled_by(maia_base::Wake::none(), cancel);
    unpacked(packed, &state, &[], |tar| {
        let mut items = Vec::new();
        while let Some(entry) = tar.next()? {
            items.extend(item(&entry));
        }
        Ok(Listing::new(items))
    })
}

fn listed(entry: contents::Entry<'_>) -> Option<Item> {
    let (path, dot) = inside(entry.name())?;
    let (folder, link) = (entry.is_folder(), entry.is_link());
    Some(Item {
        path,
        folder,
        link,
        size: entry.size().filter(|_| !folder && !link),
        modified: entry.modified(),
        same_as: None,
        dot,
    })
}

fn item(entry: &Entry) -> Option<Item> {
    let (path, dot) = inside(&entry.path)?;
    let same_as = match &entry.kind {
        Kind::Same(other) => Some(inside(other)?.0),
        _ => None,
    };
    Some(Item {
        path,
        folder: entry.kind == Kind::Folder,
        link: matches!(entry.kind, Kind::Link(_)),
        size: (entry.kind == Kind::File).then_some(entry.size),
        modified: entry.modified,
        same_as,
        dot,
    })
}

/// Those that open with a password get here only when there is no 7z.
fn refuse_locked(packed: &Packed<'_>) -> io::Result<()> {
    match packed.password {
        Some(_) => Err(missing("An archive with a password needs 7z")),
        None => Ok(()),
    }
}

/// The bytes of the file `wanted`, of which there are `most`.
pub(super) fn read(
    packed: &Packed<'_>,
    wanted: &Item,
    most: usize,
    cancel: &Cancel,
) -> io::Result<Vec<u8>> {
    refuse_locked(packed)?;
    let state = State::cancelled_by(maia_base::Wake::none(), cancel);
    let bytes = unpacked(packed, &state, &[stored(wanted)], |tar| {
        let mut bytes = None;
        while let Some(entry) = tar.next()? {
            let is_it = inside(&entry.path).is_some_and(|(path, _)| path == wanted.path);
            if is_it && entry.kind == Kind::File {
                // The last of one name counts, as when they are unpacked.
                let mut whole = Vec::new();
                tar.take(most as u64 + 1).read_to_end(&mut whole)?;
                if whole.len() > most {
                    return Err(io::ErrorKind::FileTooLarge.into());
                }
                bytes = Some(whole);
            }
        }
        Ok(bytes)
    })?;
    bytes.ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Unpacks `wanted`, folders with all in them, or else everything, into the folder `into`.
pub(super) fn unpack(
    packed: &Packed<'_>,
    state: &State,
    wanted: Option<(&[PathBuf], &Listing)>,
    into: &Path,
) -> io::Result<()> {
    refuse_locked(packed)?;
    let paths = wanted.map(|(paths, listing)| {
        let known = paths.iter().filter_map(|path| listing.get(path));
        known.collect::<Vec<_>>()
    });
    let only: Vec<OsString> = paths.iter().flatten().map(|item| stored(item)).collect();
    let paths: Option<HashSet<&Path>> =
        paths.map(|items| items.into_iter().map(|item| item.path.as_path()).collect());
    let is_wanted = |path: &Path| {
        let paths = paths.as_ref();
        paths.is_none_or(|paths| path.ancestors().any(|above| paths.contains(above)))
    };
    let mut laying = Laying {
        state,
        archive: packed.archive,
        inside: Place::within(Folder::open(into, true)?, into),
        last: None,
        links: BTreeMap::new(),
        dates: Vec::new(),
    };
    unpacked(packed, state, &only, |tar| {
        while let Some(entry) = tar.next()? {
            state.check()?;
            match inside(&entry.path) {
                Some((path, _)) if is_wanted(&path) => laying.lay(&path, &entry, tar)?,
                // Only a whole one says so: nobody can ask for one that is not listed.
                None if paths.is_none() && !is_top(&entry.path) => {
                    let path = String::from_utf8_lossy(&entry.path);
                    return Err(io::Error::other(format!("“{path}” leads out of it")));
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    laying.finish();
    Ok(())
}

/// Whether `path` is the archive's own top, "./".
fn is_top(path: &[u8]) -> bool {
    path.iter().all(|byte| matches!(byte, b'.' | b'/')) && !path.starts_with(b"..")
}

/// Files that are being unpacked into a folder of ours.
struct Laying<'a> {
    state: &'a State,
    archive: &'a Path,
    inside: Place,
    /// The folder of the last one, as the next is mostly in the same.
    last: Option<(PathBuf, Place)>,
    /// Made last, so that nothing is unpacked through them.
    links: BTreeMap<PathBuf, Vec<u8>>,
    /// Of folders. What comes into one changes them.
    dates: Vec<(PathBuf, SystemTime)>,
}

impl Laying<'_> {
    /// Lays out the last thing of `tar`. A name that this system does not take is told, and the
    /// others go on.
    fn lay(&mut self, path: &Path, entry: &Entry, tar: &mut impl Read) -> io::Result<()> {
        self.state.passing(path.file_name().unwrap_or_default());
        match self.put(path, entry, tar) {
            Err(error) if error.kind() == io::ErrorKind::InvalidFilename => {
                self.state.problem(&self.archive.join(path), &error);
                Ok(())
            }
            done => done,
        }
    }

    fn put(&mut self, path: &Path, entry: &Entry, tar: &mut impl Read) -> io::Result<()> {
        match &entry.kind {
            Kind::Folder => {
                self.folder(path)?;
                let dated = entry.modified.map(|at| (path.to_path_buf(), at));
                self.dates.extend(dated);
            }
            Kind::File => {
                let to = self.free(path)?;
                let mut file = to.folder().new_file(to.name())?;
                copy(self.state, tar, &mut file, None)?;
                if let Some(at) = entry.modified {
                    let _ = file.set_modified(at);
                }
                if entry.is_fixed {
                    let mut rights = file.metadata()?.permissions();
                    rights.set_readonly(true);
                    let _ = file.set_permissions(rights);
                }
            }
            Kind::Same(other) => {
                let to = self.free(path)?;
                let (other, _) = inside(other).ok_or(io::ErrorKind::InvalidFilename)?;
                let from = found(&self.inside, &other)?;
                if from.look()?.kind != What::File {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                fs::hard_link(from.path(), to.path())?;
            }
            Kind::Link(target) => drop(self.links.insert(path.to_path_buf(), target.clone())),
            Kind::Other => {}
        }
        Ok(())
    }

    /// The place at `path`, with nothing there any more: the later one of a name counts.
    fn free(&mut self, path: &Path) -> io::Result<Place> {
        let above = path.parent().unwrap_or(Path::new(""));
        let place = match &self.last {
            Some((last, place)) if last == above => place.clone(),
            _ => {
                let place = self.folder(above)?;
                self.last = Some((above.to_path_buf(), place.clone()));
                place
            }
        };
        let place = place.beside(path.file_name().unwrap_or_default());
        self.links.remove(path);
        if let Ok(about) = place.look() {
            if about.is_folder() {
                return Err(io::ErrorKind::IsADirectory.into());
            }
            place.unlink()?;
        }
        Ok(place)
    }

    /// The places in the folder at `path`, which is made with those above it.
    fn folder(&mut self, path: &Path) -> io::Result<Place> {
        let mut place = self.inside.clone();
        let mut so_far = PathBuf::new();
        for name in path {
            so_far.push(name);
            // One that came before has given way to it.
            self.links.remove(&so_far);
            let at = place.beside(name);
            let is_there = match at.look() {
                Ok(about) if about.is_folder() => true,
                Ok(_) => {
                    at.unlink()?;
                    false
                }
                Err(_) => false,
            };
            if !is_there {
                at.folder().new_folder(at.name())?;
            }
            place = at.enter()?;
        }
        Ok(place)
    }

    /// Makes the links and gives the folders their dates.
    fn finish(mut self) {
        for (path, target) in std::mem::take(&mut self.links) {
            // Written as this system has it.
            let target: PathBuf = Path::new(&from_bytes(target)).components().collect();
            let made = self
                .free(&path)
                .and_then(|to| to.folder().new_link(to.name(), &target));
            if let Err(error) = made {
                self.state.problem(&self.archive.join(&path), &error);
            }
        }
        // Not one that another disk or a mean archive has no date for.
        for (path, modified) in self.dates.drain(..).rev() {
            let _ = found(&self.inside, &path).and_then(|place| {
                let folder = place.folder().enter(place.name())?;
                let about = folder.about()?;
                folder.set_dates(&About { modified, ..about })
            });
        }
    }
}

/// Copies to the end of `from`, or until the job is cancelled. `counted` is how far the job was.
fn copy(
    state: &State,
    from: &mut impl Read,
    to: &mut impl Write,
    counted: Option<u64>,
) -> io::Result<u64> {
    let mut chunk = vec![0; CHUNK];
    let mut copied = 0;
    loop {
        state.check()?;
        let read = from.read(&mut chunk)?;
        if read == 0 {
            return Ok(copied);
        }
        to.write_all(chunk.get(..read).unwrap_or_default())?;
        copied += read as u64;
        if let Some(before) = counted {
            state.bytes.set_done(before + copied);
            state.tick();
        }
    }
}

/// Packs into the new file `archive`, of the kind that its name says.
pub(super) fn pack(work: &Work<'_>, archive: &Path, packing: &Packing<'_>) -> io::Result<()> {
    /// What it is called while it is made, in the folder it is made in: this name bsdtar takes.
    /// To its output it would write what fills up a tape, which not every program reads over.
    const MADE: &str = "packed";
    let state = work.state;
    let folder = archive.parent().unwrap_or(archive);
    let (from, to) = io::pipe()?;
    let making = Making::of(archive.file_name().unwrap_or_default());
    // A 7z it puts together in the folder for temporary files.
    let tool = bsdtar(work.tools)?
        .within(folder)
        .args(["-cf", MADE])
        .args(making.args_for_streams(packing.level))
        .arg("@-")
        .confined([folder, &std::env::temp_dir()], Sockets::None);
    let program = Program::new(state, tool).input(from);
    let program = if packing.along.is_none() {
        program.reads(state.bytes.get().done, packing.bytes)
    } else {
        program
    };
    together(program, io::ErrorKind::BrokenPipe, || {
        feed(work, packing, to)
    })?;
    fs::rename(folder.join(MADE), archive)
}

fn feed(work: &Work<'_>, packing: &Packing<'_>, to: PipeWriter) -> io::Result<()> {
    let mut to = BufWriter::with_capacity(CHUNK, to);
    let state = work.state;
    if let Some((along, but)) = packing.along {
        let but: HashSet<&Path> = but.iter().map(PathBuf::as_path).collect();
        let packed = Packed {
            tools: work.tools,
            archive: along,
            password: None,
            by_stream: true,
        };
        unpacked(&packed, state, &[], |tar| {
            while let Some(entry) = tar.next()? {
                let path = inside(&entry.path).map(|(path, _)| path);
                if !path.is_some_and(|path| path.ancestors().any(|above| but.contains(above))) {
                    tar.pass_on(&mut to, || state.check())?;
                }
            }
            Ok(())
        })?;
    }
    for name in packing.names {
        add(
            state,
            &packing.folder.join(name),
            name,
            packing.along.is_some(),
            &mut to,
        )?;
    }
    to.write_all(tar::END)?;
    to.flush()
}

/// Adds what is at `path` as `name`, a folder with all in it. Pipes and devices are nothing to an
/// archive.
fn add(
    state: &State,
    path: &Path,
    name: &OsStr,
    counts: bool,
    to: &mut impl Write,
) -> io::Result<()> {
    let mut left = vec![(path.to_path_buf(), PathBuf::from(name))];
    while let Some((path, name)) = left.pop() {
        state.check()?;
        let done = (|| {
            let about = fs::symlink_metadata(&path)?;
            let kind = if about.is_symlink() {
                Kind::Link(in_tar(&fs::read_link(&path)?))
            } else if about.is_dir() {
                Kind::Folder
            } else if about.is_file() {
                Kind::File
            } else {
                return Ok(());
            };
            let mut entry = Entry {
                path: in_tar(&name),
                kind,
                size: 0,
                modified: about.modified().ok(),
                is_fixed: about.permissions().readonly(),
            };
            if entry.kind != Kind::File {
                to.write_all(&tar::header(&entry))?;
                if entry.kind == Kind::Folder {
                    let mut names = super::gather::names_in(&path)?;
                    names.reverse();
                    left.extend(names.iter().map(|it| (path.join(it), name.join(it))));
                }
                return Ok(());
            }
            state.passing(name.file_name().unwrap_or_default());
            let file = File::open(&path)?;
            entry.size = file.metadata()?.len();
            to.write_all(&tar::header(&entry))?;
            let counted = counts.then(|| state.bytes.get().done);
            // No more than was said, if it grows meanwhile.
            let copied = copy(state, &mut file.take(entry.size), to, counted)?;
            if copied < entry.size {
                return Err(io::Error::other("it changed while it was read"));
            }
            to.write_all(tar::fill(entry.size))
        })();
        done.map_err(|error: io::Error| match error.kind() {
            io::ErrorKind::Interrupted | io::ErrorKind::BrokenPipe => error,
            _ => Failure::at(&path, error).said(),
        })?;
    }
    Ok(())
}

fn in_tar(path: &Path) -> Vec<u8> {
    archives::stored(path).into_encoded_bytes()
}
