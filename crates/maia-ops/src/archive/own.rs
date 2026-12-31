//! Archives read and written here, for a system whose programs for them take only the names that the
//! language of the person has letters for: zip, tar and tar.gz. A tar that is pressed in another
//! way goes through a program that does only that, and is told no name. All others are for 7z,
//! which takes every name: what is asked of one of those here is answered with `None`.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread::Builder;

use maia_base::tool::{NOWHERE, pipe};
use maia_base::work::Cancel;
use maia_base::{Sockets, Wake};
use rune_deflate::Format;

use super::along::{Along, Fate};
use super::laying::Laying;
use super::listing::{Item, Listing, Within, inside};
use super::make::{Making, Packing};
use super::names::{PRESSED, Pressed, ends_in};
use super::pour::{CHUNK, Counted, Gunzip, Press, damaged, stopped, told};
use super::programs::{Lock, complaint, missing, presser};
use super::tar::{self, BLOCK, Entry, Kind, Reader};
use super::unpack::Packed;
use super::{contents, gather, single, zip};
use crate::copy::Failure;
use crate::job::Work;
use crate::job::program::Program;
use crate::job::state::State;
use crate::sys::archives;

/// How long the path is at most that a link leads to.
const LONGEST_LINK: u64 = 64 << 10;

/// What an archive turned out to be.
enum Kept {
    /// A zip, with its table.
    Zip(Vec<u8>),
    Tar(Around),
}

/// How a tar is pressed.
#[derive(Clone, Copy)]
enum Around {
    Nothing,
    Gzip,
    /// In a way that a program knows, and which that is where it is known here.
    Other(Option<&'static Pressed>),
}

/// What `archive` is by its bytes, and by its name only where those say nothing. `None` for one
/// that is 7z's.
fn kept(archive: &Path) -> io::Result<Option<Kept>> {
    /// Tars that are pressed in ways whose first bytes are not known here.
    const OTHERS: [&[u8]; 2] = [b".tar.lz", b".tar.lzma"];
    let mut head = Vec::new();
    let file = File::open(archive)?;
    file.take(BLOCK as u64).read_to_end(&mut head)?;
    let name = archive.file_name().unwrap_or_default();
    if let Some(pressed) = PRESSED.iter().find(|it| head.starts_with(it.start)) {
        let around = match pressed.program {
            "gzip" => Around::Gzip,
            _ => Around::Other(Some(pressed)),
        };
        return Ok(Some(Kept::Tar(around)));
    }
    // Other kinds begin with nothing too.
    let is_empty = head.iter().all(|byte| *byte == 0) && ends_in(name, &[b".tar"]);
    if is_empty || head.as_array().is_some_and(tar::adds_up) {
        return Ok(Some(Kept::Tar(Around::Nothing)));
    }
    if ends_in(name, &OTHERS) {
        return Ok(Some(Kept::Tar(Around::Other(None))));
    }
    // Names in the letters of some computer are a riddle that 7z knows more about.
    let table = contents::of(archive)?;
    let table = table.filter(|table| contents::is_whole(table) && contents::is_text(table));
    Ok(table.map(Kept::Zip))
}

/// Whether an archive is read here.
pub(super) fn is_known(archive: &Path) -> io::Result<bool> {
    kept(archive).map(|kept| kept.is_some())
}

/// Has `take` read the tar in an archive. What is read of the archive counts as done.
fn with_tar<T>(
    packed: &Packed<'_>,
    state: &State,
    around: Around,
    take: impl FnOnce(&mut Reader<&mut dyn Read>) -> io::Result<T>,
) -> io::Result<T> {
    let through = |from: &mut dyn Read| take(&mut Reader::new(from));
    let counted = |file| Counted { file, state };
    let done = match around {
        Around::Nothing => {
            let file = counted(File::open(packed.archive)?);
            through(&mut BufReader::with_capacity(CHUNK, file))
        }
        Around::Gzip => {
            let file = Gunzip::new(File::open(packed.archive)?, state)?;
            through(&mut BufReader::with_capacity(CHUNK, file))
        }
        Around::Other(pressed) => {
            let (tool, file) = single::program(packed.tools, packed.archive, pressed)?;
            let (done, size) = (state.bytes.get().done, file.metadata()?.len());
            let (from, to) = pipe()?;
            let tool = tool.confined(NOWHERE, Sockets::None);
            let program = Program::new(state, tool).input(file).output(to);
            together(
                program.reads(done, size),
                io::ErrorKind::UnexpectedEof,
                || through(&mut BufReader::with_capacity(CHUNK, from)),
            )
        }
    };
    let done = done.map_err(|error| stopped(state, error))?;
    // Of one that was cancelled nothing is right, as it may have ended too soon.
    state.check()?;
    Ok(done)
}

/// Runs `program` and does `work` with the other end of its pipe. When the program ends too soon,
/// which is `cut_off` to the work, the program knows why.
fn together<T>(
    program: Program<'_>,
    cut_off: io::ErrorKind,
    work: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let stop = Cancel::new();
    let program = program.ended_by(&stop);
    let (done, ended) = std::thread::scope(|scope| {
        // One waits for the other, so with a single thread neither would get on.
        let program = Builder::new().spawn_scoped(scope, || program.run(|_| false))?;
        let done = work();
        if done.as_ref().is_err_and(|error| error.kind() != cut_off) {
            stop.cancel();
        }
        let ended = program.join();
        let ended = ended.unwrap_or_else(|panic| resume_unwind(panic));
        Ok::<_, io::Error>((done, ended))
    })?;
    match (done, ended) {
        (Err(error), _) if error.kind() != cut_off => Err(error),
        (done, Ok(ended)) if ended.ok => done,
        (_, Ok(ended)) => Err(complaint(&ended.complaint, None)),
        (_, Err(error)) => Err(error),
    }
}

/// What is in an archive. A password would tell no more.
pub(super) fn list(packed: &Packed<'_>, cancel: &Cancel) -> io::Result<Option<Listing>> {
    let items = match kept(packed.archive)? {
        None => return Ok(None),
        Some(Kept::Zip(table)) => contents::entries(&table).filter_map(listed).collect(),
        Some(Kept::Tar(around)) => {
            let state = State::cancelled_by(Wake::none(), cancel);
            with_tar(packed, &state, around, |tar| {
                let mut items = Vec::new();
                while let Some(entry) = tar.next()? {
                    state.check()?;
                    items.extend(item(&entry));
                }
                Ok(items)
            })?
        }
    };
    Ok(Some(Listing::new(items)))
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

/// The bytes of a file in the zip `file`.
fn body<'a>(
    packed: &Packed<'_>,
    file: &'a File,
    entry: contents::Entry<'_>,
    state: &'a State,
) -> io::Result<zip::Body<'a>> {
    if entry.is_locked() {
        // With a password 7z was asked before, if there is one.
        return Err(match packed.password {
            Some(_) => missing(archives::NEEDS_SEVEN),
            None => Lock::error(None),
        });
    }
    zip::Body::of(file, entry, state)
}

/// The bytes of the file `wanted`, of which there may be `most`.
pub(super) fn read(
    packed: &Packed<'_>,
    wanted: &Item,
    most: usize,
    cancel: &Cancel,
) -> io::Result<Option<Vec<u8>>> {
    let state = State::cancelled_by(Wake::none(), cancel);
    let whole = |from: &mut dyn Read| {
        let mut whole = Vec::new();
        from.take(most as u64 + 1).read_to_end(&mut whole)?;
        if whole.len() > most {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(whole)
    };
    let is_it = |name: &[u8]| inside(name).is_some_and(|(path, _)| path == wanted.path);
    // The last of one name counts, as when they are unpacked.
    let bytes = match kept(packed.archive)? {
        None => return Ok(None),
        Some(Kept::Zip(table)) => {
            let last = contents::entries(&table).filter(|entry| is_it(entry.name()));
            let Some(entry) = last.last() else {
                return Err(io::ErrorKind::NotFound.into());
            };
            if !entry.is_locked() && !zip::is_known(entry) {
                return Ok(None);
            }
            let file = File::open(packed.archive)?;
            let mut body = body(packed, &file, entry, &state)?;
            Some(whole(&mut body).map_err(told)?)
        }
        Some(Kept::Tar(around)) => with_tar(packed, &state, around, |tar| {
            let mut bytes = None;
            while let Some(entry) = tar.next()? {
                state.check()?;
                if entry.kind == Kind::File && is_it(&entry.path) {
                    bytes = Some(whole(tar)?);
                }
            }
            Ok(bytes)
        })?,
    };
    bytes.map_or(Err(io::ErrorKind::NotFound.into()), |bytes| Ok(Some(bytes)))
}

/// Unpacks `wanted`, folders with all in them, or else everything, into the folder `into`.
pub(super) fn unpack(
    packed: &Packed<'_>,
    state: &State,
    wanted: Option<&[PathBuf]>,
    into: &Path,
) -> io::Result<Option<()>> {
    let Some(kept) = kept(packed.archive)? else {
        return Ok(None);
    };
    // Where one goes. Only a whole one says of a name that it is bad: nobody can ask for what is
    // not listed.
    let wanted = wanted.map(Within::new);
    let place = |name: &[u8]| match (inside(name), &wanted) {
        (Some((path, _)), Some(wanted)) => Ok(wanted.has(&path).then_some(path)),
        (Some((path, _)), None) => Ok(Some(path)),
        (None, None) if !is_top(name) => {
            let name = String::from_utf8_lossy(name);
            Err(io::Error::other(format!("“{name}” leads out of it")))
        }
        (None, _) => Ok(None),
    };
    let mut laying = Laying::new(state, packed.archive, into)?;
    match kept {
        Kept::Zip(table) => {
            let mut all = Vec::new();
            for entry in contents::entries(&table) {
                all.extend(place(entry.name())?.map(|path| (path, entry)));
            }
            let is_known = |entry| contents::Entry::is_locked(entry) || zip::is_known(entry);
            if !all.iter().all(|(_, entry)| is_known(*entry)) {
                return Ok(None);
            }
            let file = File::open(packed.archive)?;
            for (path, entry) in all {
                state.check()?;
                let mut body = body(packed, &file, entry, state)?;
                let entry = in_zip(entry, &mut body).map_err(told)?;
                laying.lay(&path, &entry, &mut body).map_err(told)?;
            }
        }
        Kept::Tar(around) => with_tar(packed, state, around, |tar| {
            while let Some(entry) = tar.next()? {
                state.check()?;
                if let Some(path) = place(&entry.path)? {
                    laying.lay(&path, &entry, tar)?;
                }
            }
            Ok(())
        })?,
    }
    laying.finish();
    Ok(Some(()))
}

/// `entry` as one of a tar. Where a link leads is what is in it.
fn in_zip(entry: contents::Entry<'_>, body: &mut zip::Body<'_>) -> io::Result<Entry> {
    let kind = if entry.is_link() {
        let mut target = Vec::new();
        body.take(LONGEST_LINK).read_to_end(&mut target)?;
        Kind::Link(target)
    } else if entry.is_folder() {
        Kind::Folder
    } else {
        Kind::File
    };
    Ok(Entry {
        path: entry.name().to_vec(),
        kind,
        size: entry.size().ok_or_else(damaged)?,
        modified: entry.modified(),
        is_fixed: entry.is_fixed(),
    })
}

/// Whether `path` is the archive's own top, "./".
fn is_top(path: &[u8]) -> bool {
    path.iter().all(|byte| matches!(byte, b'.' | b'/')) && !path.starts_with(b"..")
}

/// Packs into the new file `archive`, of the kind that its name says.
pub(super) fn pack(work: &Work<'_>, archive: &Path, packing: &Packing<'_>) -> io::Result<()> {
    let state = work.state;
    let making = Making::of(archive.file_name().unwrap_or_default());
    let level = packing.level.number(false);
    let file = File::create_new(archive)?;
    if making.format == "zip" {
        let mut to = zip::Writer::new(file, level);
        if let Some((archive, along)) = Along::of(packing) {
            carry_zip(state, archive, along, &mut to)?;
        }
        add_all(state, packing, |entry, from| to.add(state, entry, from))?;
        return to.finish();
    }
    match making.filter.map(|(_, program)| program) {
        None => {
            let file = BufWriter::with_capacity(CHUNK, file);
            write_tar(work, packing, file).map(drop)
        }
        Some("gzip") => {
            let file = BufWriter::with_capacity(CHUNK, file);
            let pressed = write_tar(work, packing, Press::new(file, Format::Gzip, level))?;
            pressed.finish()?.flush()
        }
        Some(program) => {
            let level = packing.level.number(program == "zstd");
            let tool = presser(work.tools, program, level)?;
            let (from, to) = pipe()?;
            let tool = tool.confined(NOWHERE, Sockets::None);
            let program = Program::new(state, tool).input(from).output(file);
            together(program, io::ErrorKind::BrokenPipe, || {
                write_tar(work, packing, BufWriter::with_capacity(CHUNK, to)).map(drop)
            })
        }
    }
}

/// Writes the tar with all that goes in, and gives back what it was written to.
fn write_tar<W: Write>(work: &Work<'_>, packing: &Packing<'_>, to: W) -> io::Result<W> {
    let state = work.state;
    let mut to = tar::Writer(to);
    if let Some((archive, mut along)) = Along::of(packing) {
        let packed = Packed {
            tools: work.tools,
            archive,
            password: None,
            is_own: true,
        };
        let Some(Kept::Tar(around)) = kept(archive)? else {
            return Err(damaged());
        };
        with_tar(&packed, state, around, |tar| {
            while let Some(entry) = tar.next()? {
                state.check()?;
                let name = match along.fate(&entry.path, entry.kind == Kind::Folder) {
                    Fate::Goes => continue,
                    Fate::Stays => None,
                    Fate::Renamed(name) => Some(name),
                };
                let target = match &entry.kind {
                    Kind::Same(other) => match along.fate(other, false) {
                        Fate::Renamed(target) => Some(target),
                        _ => None,
                    },
                    _ => None,
                };
                tar.pass_on(&mut to.0, &[name, target], || state.check())?;
            }
            along.end()
        })?;
    }
    add_all(state, packing, |entry, from| to.add(state, entry, from))?;
    to.finish()
}

fn carry_zip(
    state: &State,
    archive: &Path,
    mut along: Along<'_>,
    to: &mut zip::Writer,
) -> io::Result<()> {
    let Some(Kept::Zip(table)) = kept(archive)? else {
        return Err(damaged());
    };
    let file = File::open(archive)?;
    for entry in contents::entries(&table) {
        state.check()?;
        let name = match along.fate(entry.name(), entry.name().ends_with(b"/")) {
            Fate::Goes => continue,
            Fate::Stays => None,
            Fate::Renamed(name) => Some(name),
        };
        to.carry(state, &file, entry, name).map_err(told)?;
    }
    along.end()
}

/// Gives all that goes in to `add`, which says how many bytes of it there were: folders before
/// what is in them. Pipes and devices are nothing to an archive.
fn add_all(
    state: &State,
    packing: &Packing<'_>,
    mut add: impl FnMut(&Entry, &mut dyn Read) -> io::Result<u64>,
) -> io::Result<()> {
    let names = packing.names.iter().rev();
    let mut left: Vec<_> = names
        .map(|name| (packing.folder.join(name), PathBuf::from(name)))
        .collect();
    while let Some((path, name)) = left.pop() {
        state.check()?;
        let done = add_one(state, &path, &name, &mut add).and_then(|is_folder| {
            if is_folder {
                let names = gather::names_in(&path)?;
                let inside = names.iter().rev();
                left.extend(inside.map(|it| (path.join(it), name.join(it))));
            }
            Ok(())
        });
        done.map_err(|error| match error.kind() {
            // These are not about this one.
            io::ErrorKind::Interrupted | io::ErrorKind::BrokenPipe | io::ErrorKind::StorageFull => {
                error
            }
            _ => Failure::at(&path, error).said(),
        })?;
    }
    Ok(())
}

/// Gives what is at `path` to `add` as `name`. Says whether it is a folder.
fn add_one(
    state: &State,
    path: &Path,
    name: &Path,
    add: &mut impl FnMut(&Entry, &mut dyn Read) -> io::Result<u64>,
) -> io::Result<bool> {
    let about = fs::symlink_metadata(path)?;
    let kind = if about.is_symlink() {
        Kind::Link(as_kept(&fs::read_link(path)?))
    } else if about.is_dir() {
        Kind::Folder
    } else if about.is_file() {
        Kind::File
    } else {
        return Ok(false);
    };
    let is_folder = kind == Kind::Folder;
    let mut entry = Entry {
        path: as_kept(name),
        kind,
        size: 0,
        modified: about.modified().ok(),
        is_fixed: about.permissions().readonly(),
    };
    if entry.kind != Kind::File {
        add(&entry, &mut io::empty())?;
        return Ok(is_folder);
    }
    state.passing(name.file_name().unwrap_or_else(|| OsStr::new("")));
    let file = File::open(path)?;
    entry.size = file.metadata()?.len();
    // No more than was said, if it grows meanwhile.
    if add(&entry, &mut file.take(entry.size))? < entry.size {
        return Err(io::Error::other("it changed while it was read"));
    }
    Ok(is_folder)
}

/// `path` with `/` between its names.
pub(super) fn as_kept(path: &Path) -> Vec<u8> {
    archives::stored(path).into_encoded_bytes()
}
