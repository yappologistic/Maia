//! Archives as folders, by way of `bsdtar` (zip, tar and its compressions, 7z, rar, iso, cpio,
//! deb, rpm) and `7z`. A path inside an archive is the archive's own path with the path inside it
//! after it. What is in one is unpacked to be opened or copied out; it is changed by
//! [`Task::ChangeArchive`](crate::Task::ChangeArchive). One compressed file (notes.txt.gz) is an
//! archive with one file in it.

mod alike;
mod along;
mod contents;
mod edit;
mod gather;
mod laying;
mod listing;
mod lock;
mod make;
mod names;
mod own;
mod pour;
mod programs;
mod replacing;
mod single;
mod tar;
#[cfg(test)]
mod tests;
mod unpack;
mod zip;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use maia_base::Sockets;
use maia_base::Wake;
use maia_base::files::private_folder;
use maia_base::tool::{Answer, NOWHERE, Tool, Tools};
use maia_base::work::{Cancel, lock};

use crate::job::program::{Program, Said};
use crate::job::state::State;
use crate::place::Place;
use crate::renew::Version;
use crate::stage::Stage;
use crate::sys::archives::IS_OWN;

pub use edit::{Change, can_change, name_problem};
pub use listing::{Item, Listing};
pub use make::{Format, Level};
pub use names::{group, is_archive, is_single, split, stem};
pub use programs::{Lock, NEEDS, Secret, available, can_lock, can_make};

pub(crate) use edit::change;
pub(crate) use make::{compress, free};
pub(crate) use unpack::{extract, what};

use programs::{Names, complaint, is_for_seven, literal, reading, seven};
use replacing::Replacing;
use unpack::Packed;

/// Listings kept: as many as there are likely to be tabs in archives.
const MOST_LISTINGS: usize = 8;
/// Entries in all the listings kept, which is what they take room by; some 100 MB. The newest
/// is kept however long it is, as it is on screen.
const MOST_ITEMS: usize = 500_000;
/// Passwords kept; the oldest is asked for again.
const MOST_PASSWORDS: usize = 64;
/// Versions of archives that files unpacked to be opened are kept from.
const MOST_OPENED: usize = 32;
/// The longest a listing may be, in bytes: a million entries and more.
const LONGEST_LISTING: usize = 256 << 20;
/// How long reading one may take. A compressed tar has to be unpacked to be listed.
const LONGEST_READ: Duration = Duration::from_mins(10);

#[derive(Debug)]
struct Kept {
    archive: PathBuf,
    version: Version,
    listing: Arc<Listing>,
}

#[derive(Debug, Default)]
struct Memory {
    /// Oldest first, like the listings.
    passwords: Vec<(PathBuf, Secret)>,
    listings: Vec<Kept>,
}

/// Reads archives, and remembers what was in the last ones and the passwords given for them, for
/// as long as Maia runs and nowhere but in memory. Clones share it. Paths have to be absolute.
#[derive(Clone, Debug)]
pub struct Archives {
    tools: Tools,
    memory: Arc<Mutex<Memory>>,
    replacing: Arc<Replacing>,
    /// Zips and tars are read and written here, as bsdtar would not take every name.
    is_own: bool,
}

impl Archives {
    /// Reads archives with the programs of `tools`.
    pub fn new(tools: Tools) -> Self {
        Self {
            tools,
            memory: Arc::default(),
            replacing: Arc::default(),
            is_own: IS_OWN,
        }
    }

    /// As on a system whose bsdtar takes only some names.
    #[cfg(test)]
    pub(crate) fn own(mut self) -> Self {
        self.is_own = true;
        self
    }

    fn packed<'a>(&'a self, archive: &'a Path, password: Option<&'a Secret>) -> Packed<'a> {
        Packed {
            tools: &self.tools,
            archive,
            password,
            is_own: self.is_own,
        }
    }

    /// Uses `password` for `archive` from now on.
    pub fn set_password(&self, archive: &Path, password: Secret) {
        let mut memory = lock(&self.memory);
        memory.passwords.retain(|(known, _)| known != archive);
        if memory.passwords.len() >= MOST_PASSWORDS {
            memory.passwords.remove(0);
        }
        memory.passwords.push((archive.to_path_buf(), password));
    }

    fn password(&self, archive: &Path) -> Option<Secret> {
        let memory = lock(&self.memory);
        let known = memory.passwords.iter().find(|(known, _)| known == archive);
        known.map(|(_, password)| password.clone())
    }

    /// What is in `archive`, if that was read before: cheap, but it may have changed since.
    pub fn listed(&self, archive: &Path) -> Option<Arc<Listing>> {
        let memory = lock(&self.memory);
        let kept = memory.listings.iter().find(|kept| kept.archive == archive);
        kept.map(|kept| Arc::clone(&kept.listing))
    }

    /// Everything in `archive`, read anew only when it changed. [`Lock::of`] the error tells that
    /// it takes a password.
    pub fn list(&self, archive: &Path, cancel: &Cancel) -> io::Result<Arc<Listing>> {
        let version = Version::of(archive)?;
        let mut memory = lock(&self.memory);
        let known = |kept: &Kept| kept.archive == archive && kept.version == version;
        if let Some(at) = memory.listings.iter().position(known) {
            let kept = memory.listings.remove(at);
            let listing = Arc::clone(&kept.listing);
            memory.listings.push(kept);
            return Ok(listing);
        }
        drop(memory);
        let listing = if is_single(archive) {
            single::list(&self.tools, archive, cancel)?
        } else {
            self.list_several(archive, cancel)?
        };
        let listing = Arc::new(listing);
        let mut memory = lock(&self.memory);
        memory.listings.retain(|kept| kept.archive != archive);
        memory.listings.push(Kept {
            archive: archive.to_path_buf(),
            version,
            listing: Arc::clone(&listing),
        });
        while memory.listings.len() > 1
            && (memory.listings.len() > MOST_LISTINGS || items(&memory.listings) > MOST_ITEMS)
        {
            memory.listings.remove(0);
        }
        Ok(listing)
    }

    fn list_several(&self, archive: &Path, cancel: &Cancel) -> io::Result<Listing> {
        let password = self.password(archive);
        let password = password.as_ref();
        if self.is_own {
            if let Some(listing) = own::list(&self.packed(archive, password), cancel)? {
                return Ok(listing);
            }
        } else {
            let tool = reading(&self.tools, password)?.arg("-tvf").arg(archive);
            let answer = run(tool, password, LONGEST_LISTING, cancel)?;
            // At one unreadable name it goes on with the rest and says at the end that it failed.
            if answer.ok() || !answer.out.is_empty() {
                return Ok(listing::of_bsdtar(&answer.out, SystemTime::now()));
            }
            let error = complaint(&answer.complaint, password);
            if !is_for_seven(&error) {
                return Err(error);
            }
        }
        // A 7z that hides its names too, or whatever is not read here.
        let tool = seven(&self.tools)?
            .args(["l", "-slt", "-ba", "--"])
            .arg(archive);
        let answer = run(tool, password, LONGEST_LISTING, cancel)?;
        if !answer.ok() {
            return Err(complaint(&answer.complaint, password));
        }
        Ok(listing::of_seven(&answer.out))
    }

    /// The bytes of one file in an archive, without putting it on the disk: a page of a comic, a
    /// chapter of a book. More than `most` is an error.
    pub fn read(
        &self,
        archive: &Path,
        path: &Path,
        most: usize,
        cancel: &Cancel,
    ) -> io::Result<Vec<u8>> {
        let listing = self.list(archive, cancel)?;
        let item = listing.get(path).filter(|item| !item.folder);
        let item = item.ok_or(io::ErrorKind::NotFound)?;
        // What one of these says of its size may be wrong. It is stopped at `most` as well.
        if is_single(archive) {
            return single::read(&self.tools, archive, most, cancel);
        }
        if item.size.is_some_and(|size| size > most as u64) {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let password = self.password(archive);
        let password = password.as_ref();
        let with_seven = || {
            let tool = seven(&self.tools)?.args(["e", "-so", "-bsp0", "-spd", "--"]);
            let answer = run(tool.arg(archive).arg(path), password, most, cancel)?;
            if answer.ok() {
                return Ok(answer.out);
            }
            Err(complaint(&answer.complaint, password))
        };
        if self.packed(archive, password).starts_with_seven() {
            return with_seven();
        }
        if self.is_own {
            let bytes = own::read(&self.packed(archive, password), item, most, cancel)?;
            return bytes.map_or_else(with_seven, Ok);
        }
        let tool = reading(&self.tools, password)?.arg("-xOf").arg(archive);
        let tool = tool.arg("--").arg(unpack::stored(item));
        match answer_or(run(tool, password, most, cancel)?, password) {
            Err(error) if is_for_seven(&error) => with_seven(),
            other => other,
        }
    }

    /// Unpacks one file to be opened with a program, into a folder of its own below `cache`, and
    /// says where it is. The same file of the same version is unpacked once.
    pub fn copy_to_open(
        &self,
        archive: &Path,
        path: &Path,
        cache: &Path,
        cancel: &Cancel,
    ) -> io::Result<PathBuf> {
        let folder = cache.join(cache_name(archive, &Version::of(archive)?));
        let opened = folder.join(path);
        if fs::symlink_metadata(&opened).is_ok() {
            return Ok(opened);
        }
        private_folder(&folder)?;
        let at = Place::new(&folder)?;
        // In a stage first: a refused password leaves a file of zeros behind.
        let stage = Stage::new(&at, at.name())?;
        let state = State::cancelled_by(Wake::none(), cancel);
        let password = self.password(archive);
        let packed = self.packed(archive, password.as_ref());
        let listing = self.list(archive, cancel)?;
        let paths = [path.to_path_buf()];
        unpack::unpack(&packed, &state, Some((&paths, &listing)), &stage.path())?;
        unpack::pass_mark_on(archive, &stage.path(), &state)?;
        let unpacked = unpack::found(stage.inside(), path)?;
        private_folder(opened.parent().unwrap_or(&folder))?;
        match unpacked.move_to(&Place::new(&opened)?) {
            // Someone else unpacked it in the meantime: it is the same.
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        drop(stage);
        forget_oldest(cache, &folder);
        Ok(opened)
    }
}

fn items(listings: &[Kept]) -> usize {
    listings.iter().map(|kept| kept.listing.all().len()).sum()
}

fn run(tool: Tool, password: Option<&Secret>, most: usize, cancel: &Cancel) -> io::Result<Answer> {
    let told = password.map_or_else(Vec::new, |password| password.told(1));
    let tool = tool.input(told).most_output(most);
    let tool = tool.confined(NOWHERE, Sockets::None);
    tool.timeout(LONGEST_READ).cancel(cancel).run()
}

fn answer_or(answer: Answer, password: Option<&Secret>) -> io::Result<Vec<u8>> {
    if answer.ok() {
        Ok(answer.out)
    } else {
        Err(complaint(&answer.complaint, password))
    }
}

/// The folder for what is opened from one version of an archive. What tells it apart is only
/// that no two should meet, so any good mix of the bytes does.
fn cache_name(archive: &Path, version: &Version) -> String {
    use std::fmt::Write;
    let mut name = String::new();
    // FNV-1a, from two starts.
    for start in [0xcbf2_9ce4_8422_2325_u64, 0x9e37_79b9_7f4a_7c15] {
        let mut hash = start;
        let version = format!("{version:?}");
        let bytes = archive
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .chain(version.as_bytes());
        for &byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        let _ = write!(name, "{hash:016x}");
    }
    name
}

/// Removes what was opened longest ago, once there is a lot of it. Programs that still have a
/// file open keep it.
fn forget_oldest(cache: &Path, current: &Path) {
    let Ok(folders) = fs::read_dir(cache) else {
        return;
    };
    let dated = folders.flatten().filter_map(|entry| {
        let about = entry.metadata().ok().filter(fs::Metadata::is_dir)?;
        Some((about.modified().ok()?, entry.path()))
    });
    let mut folders: Vec<_> = dated.filter(|(_, path)| path != current).collect();
    folders.sort_unstable();
    let extra = (folders.len() + 1).saturating_sub(MOST_OPENED);
    for (_, folder) in folders.into_iter().take(extra) {
        if let Ok(place) = Place::new(&folder) {
            let _ = crate::remove::ours(&place);
        }
    }
}

/// Runs a program for a job. The name it says it is at is shown, and a password is told `times`
/// over.
fn work_with(
    program: Program<'_>,
    state: &State,
    password: Option<(&Secret, usize)>,
) -> io::Result<()> {
    let told = password.map_or_else(Vec::new, |(password, times)| password.told(times));
    // bsdtar: "x docs/notes.txt", with what went wrong after a colon.
    let name = |line: &[u8]| -> Option<PathBuf> {
        let name = line.strip_prefix(b"x ").or(line.strip_prefix(b"a "))?;
        let name = std::str::from_utf8(name).ok()?;
        (!name.contains(": ")).then(|| PathBuf::from(name))
    };
    let ended = program.tell(told).run(|said| {
        let line = match said {
            Said::Out(line) | Said::Complaint(line) | Said::Begun(line) => line,
        };
        let name = name(line);
        if let Some(name) = &name {
            state.passing(name.file_name().unwrap_or_default());
        }
        name.is_some()
    })?;
    if ended.ok {
        Ok(())
    } else {
        Err(complaint(
            &ended.complaint,
            password.map(|(password, _)| password),
        ))
    }
}
