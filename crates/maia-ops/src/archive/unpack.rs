//! Unpacking: into a hidden folder beside where it goes, and from there under names that are
//! free, once all of it is there. A failed or refused one leaves half a file, or one of zeros.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use maia_base::Sockets;
use maia_base::files::{may_write, writable};
use maia_base::internet::Mark;
use maia_base::tool::{Tool, Tools};
use maia_base::work::lock;

use super::alike;
use super::listing::{Item, Listing};
use super::programs::{suits_seven, tell_seven};
use super::{
    Names, Secret, is_for_seven, is_single, literal, own, reading, seven, single, stem, work_with,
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
    /// See [`Archives::is_own`](super::Archives).
    pub(super) is_own: bool,
}

impl Packed<'_> {
    /// Whether 7z is asked first: with a password it is quicker, or the only one that takes it.
    pub(super) fn starts_with_seven(&self) -> bool {
        self.password.is_some()
            && (self.is_own || suits_seven(self.archive))
            && seven(self.tools).is_ok()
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
        is_own,
    } = *packed;
    let paths = wanted.map(|(paths, _)| paths);
    let name = archive.file_name().unwrap_or_default();
    let size = fs::metadata(archive)?.len();
    let from = state.bytes.get().done;
    let program = |tool| Program::new(state, tool).reads(from, size);
    if is_single(archive) {
        return single::unpack(tools, state, archive, &into.join(stem(name)));
    }
    let with_seven = || {
        let mut target = OsString::from("-o");
        target.push(into);
        let tool = seven(tools)?;
        let tool = tool.args(["x", "-bso0", "-bsp0", "-y", "-spd"]).arg(target);
        let tool = tell_seven(tool, archive, paths.unwrap_or_default())?;
        let tool = tool.confined([into], Sockets::None);
        let told = password.map(|password| (password, 1));
        work_with(program(tool), state, told)
    };
    if packed.starts_with_seven() {
        return with_seven();
    }
    if is_own {
        return own::unpack(packed, state, paths, into)?.map_or_else(with_seven, Ok);
    }
    let told = password.map(|password| (password, 1));
    let named = wanted.map(|(paths, listing)| patterns(paths, listing));
    match work_with(program(by_name(packed, named, into)?), state, told) {
        Err(error) if is_for_seven(&error) => with_seven(),
        done => done,
    }
}

/// `bsdtar` told to unpack what the patterns fit, or everything.
fn by_name(packed: &Packed<'_>, named: Option<Patterns>, into: &Path) -> io::Result<Tool> {
    // Whoever is asked for an administrator's rights gets no files of other people's either.
    let tool = reading(packed.tools, packed.password)?
        .args(["--no-same-owner", "--no-same-permissions", "-xvf"])
        .arg(packed.archive)
        .arg("-C")
        .arg(into)
        .confined([into], Sockets::None);
    let Some(Patterns { all, has_whole }) = named else {
        return Ok(tool);
    };
    let tool = if has_whole {
        // What is stored under a name that is not listed would come with the rest.
        tool.args(["..", "/*", "^.$"].iter().flat_map(|no| ["--exclude", no]))
    } else {
        tool
    };
    Names::new(all, 0).hand_to(tool.args(["--null", "-T"]))
}

/// What fits the names in an archive that are to be unpacked.
struct Patterns {
    all: Vec<OsString>,
    /// One is for everything in a folder.
    has_whole: bool,
}

/// Chosen things of one folder that are each given to `bsdtar`.
const FEW: usize = 8;

/// The patterns that fit `paths` and what is in them, with one alone for all that a folder has.
/// `bsdtar` holds each name in the archive against each pattern: all of ten thousand photos took it
/// two seconds one by one, and of twenty thousand nine.
fn patterns(paths: &[PathBuf], listing: &Listing) -> Patterns {
    let mut chosen: BTreeMap<Option<&Path>, BTreeSet<&Path>> = BTreeMap::new();
    for path in paths {
        chosen.entry(path.parent()).or_default().insert(path);
    }
    let (mut patterns, mut has_whole) = (Vec::new(), false);
    for (folder, chosen) in chosen {
        let all = folder.map_or(&[][..], |folder| listing.folder(folder));
        // One stored as "./name" is another to it than "name".
        let dot = all.first().is_some_and(|item| item.dot);
        let is_chosen = |item: &Item| item.dot == dot && chosen.contains(&*item.path);
        if chosen.len() > FEW && chosen.len() == all.len() && all.iter().all(is_chosen) {
            // Not the folder itself, whose rights could be in the way of what is moved out of it.
            let mut whole = OsString::from(if dot { "./" } else { "" });
            if let Some(folder) = folder.filter(|folder| !folder.as_os_str().is_empty()) {
                whole.push(literal(folder));
                whole.push("/");
            }
            whole.push("?*");
            patterns.push(whole);
            has_whole = true;
        } else {
            patterns.extend(chosen.iter().map(|path| match listing.get(path) {
                Some(item) => stored(item),
                None => literal(path),
            }));
        }
    }
    Patterns {
        all: patterns,
        has_whole,
    }
}

/// Marks all that was unpacked into `folder` as from the internet, if `archive` is. Whoever unpacks
/// it, none does this.
pub(super) fn pass_mark_on(archive: &Path, folder: &Path, state: &State) -> io::Result<()> {
    match Mark::of(archive)? {
        Some(mark) => mark.give(folder, &|| state.check()),
        None => Ok(()),
    }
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
        is_own: work.archives.is_own,
    };
    let caseless = stage.is_caseless() && !is_single(archive);
    let listing = if paths.is_empty() && !caseless {
        None
    } else {
        Some(work.archives.list(archive, state.cancel_signal())?)
    };
    let wanted = listing.as_deref().filter(|_| !paths.is_empty());
    let all_of = match wanted {
        Some(listing) if caseless => alike::with_folders(listing, paths),
        _ => paths.to_vec(),
    };
    unpack(
        &packed,
        state,
        wanted.map(|listing| (&*all_of, listing)),
        &folder,
    )?;
    let mut renamed = HashMap::new();
    if let Some(listing) = listing.as_deref().filter(|_| caseless) {
        let wanted = (listing, (!paths.is_empty()).then_some(paths));
        renamed = alike::set_right(&packed, state, wanted, &folder, &stage)?;
        for path in renamed.keys().filter(|path| alike::is_told(path, paths)) {
            state.remark(&archive.join(path), Note::Renamed);
        }
    }
    pass_mark_on(archive, &folder, state)?;
    let land = if paths.is_empty() {
        vec![only_one(&folder)?.map_or_else(
            || (all.clone(), all.clone()),
            |one| (one.clone(), all.join(one)),
        )]
    } else {
        let at = |path: &PathBuf| (path.clone(), all.join(alike::place_of(path, &renamed)));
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::SystemTime;

    use maia_testkit::{TempFolder, cases, needs};

    use super::super::listing::of_bsdtar;
    use super::super::tar::{END, Entry, Kind, header};
    use super::*;
    use crate::fixture::tree;
    use crate::sys::archives;

    /// Also where the archive has names that lead elsewhere, or say one thing in two ways.
    #[test]
    fn all_that_a_folder_has_is_what_each_of_it_would_be() {
        // Where names are read here, none is given to it.
        if archives::IS_OWN || !needs(&["bsdtar"]) {
            return;
        }
        let tools = Tools::system();
        let whole = Cell::new(0);
        cases(30, |dice| {
            let dir = TempFolder::new();
            let archive = dir.path().join("x.tar");
            let mut names = Vec::new();
            let most = *dice.one_of(&["", "a/", "a/b/"]);
            for at in 0..FEW + dice.below(8) {
                let name = dice.one_of(&["x", "[y]*", "?", "ß", "x y"]);
                let end = dice.one_of(&["", "", "/", "/in"]);
                let other = *dice.one_of(&["", "a/", "a/b/"]);
                let folder = if dice.once_in(9) { other } else { most };
                names.push(format!("{folder}{name}{at}{end}"));
            }
            if dice.once_in(3) {
                names = names.iter().map(|name| format!("./{name}")).collect();
            }
            for _ in 0..dice.below(3) {
                let odd = [
                    "./", "/x1", "/a/x1", "a/../x1", "a/./x1", "a//x1", "./a/x1", "a/",
                ];
                let at = dice.below(names.len());
                names.insert(at, (*dice.one_of(&odd)).to_owned());
            }
            let mut tar = Vec::new();
            for name in &names {
                let is_folder = name.ends_with('/');
                tar.extend(header(&Entry {
                    path: name.clone().into(),
                    kind: if is_folder { Kind::Folder } else { Kind::File },
                    size: 0,
                    modified: Some(SystemTime::UNIX_EPOCH),
                    is_fixed: false,
                }));
            }
            tar.extend(END);
            fs::write(&archive, tar).unwrap();
            let told = reading(&tools, None).unwrap().arg("-tvf").arg(&archive);
            let listing = of_bsdtar(&told.run().unwrap().out, SystemTime::now());
            let folder = Path::new(most);
            let chosen = listing.folder(folder).iter().map(|item| item.path.clone());
            let chosen: Vec<PathBuf> = chosen.collect();
            let simple = Patterns {
                all: chosen
                    .iter()
                    .map(|path| stored(listing.get(path).unwrap()))
                    .collect(),
                has_whole: false,
            };
            let quick = patterns(&chosen, &listing);
            whole.set(whole.get() + usize::from(quick.has_whole));
            assert_eq!(quick.has_whole, quick.all.len() < simple.all.len());
            let packed = Packed {
                tools: &tools,
                archive: &archive,
                password: None,
                is_own: false,
            };
            let [quick, simple] = [("quick", quick), ("simple", simple)].map(|(name, named)| {
                let into = dir.path().join(name);
                fs::create_dir(&into).unwrap();
                let answer = by_name(&packed, Some(named), &into).unwrap().run().unwrap();
                (answer.ok(), tree(&into))
            });
            assert_eq!(quick.1, simple.1, "{folder:?} of {names:?}");
            // One by one a chosen folder brings a name along that leads out of it, and all is
            // refused. Nobody asked for that name, as it is not listed: here it is left out.
            let leads_out = names.iter().any(|name| name.contains(".."));
            assert!(
                quick.0 == simple.0 || quick.0 && leads_out,
                "{quick:?}, {simple:?}: {folder:?} of {names:?}"
            );
        });
        assert!(whole.get() > 5, "{}", whole.get());
    }
}
