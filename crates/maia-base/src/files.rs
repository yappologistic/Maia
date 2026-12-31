//! Reading and writing files so that a crash, a full disk or a strange file does no harm.

use std::ffi::OsStr;
use std::fs::{self, File, FileType, Metadata, OpenOptions, Permissions, TryLockError};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::names::PART;
use crate::sys::{cloud, disk};

/// The largest file of ours that is read back. They are a few hundred kilobytes at most.
pub const LARGEST_OWN: u64 = 64 << 20;

/// `path` opened for reading when it is a plain file (links are followed), else `None`.
///
/// Opened without waiting: a named pipe opened the usual way blocks until something writes to
/// it, which would hang the worker for good.
pub fn open_plain(path: &Path) -> Option<File> {
    open_if(path, Metadata::is_file)
}

/// The same for what reads files that nobody asked for: `None` also for one whose content is
/// elsewhere, see [`is_elsewhere`].
pub fn open_here(path: &Path) -> Option<File> {
    open_if(path, |about| about.is_file() && !is_elsewhere(about))
}

fn open_if(path: &Path, fits: impl FnOnce(&Metadata) -> bool) -> Option<File> {
    let mut options = OpenOptions::new();
    let file = disk::open(options.read(true), path).ok()?;
    fits(&file.metadata().ok()?).then_some(file)
}

/// At most `limit` bytes from the start of a plain file.
pub fn read_start(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    open_plain(path)?.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Writes `bytes` beside `path` and moves them over it once they are on the disk, so a crash
/// leaves the old file or the new one, never half of either. Folders are made as needed, the
/// new file is for its owner only unless one was there, whose permissions it keeps.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    make_whole(path, |file| file.write_all(bytes))
}

/// The same with what `fill` writes.
fn make_whole(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let replaced = fs::metadata(path).ok();
    path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut options = OpenOptions::new();
    let (part, mut file) = new_part(
        folder,
        disk::with_rights_of(&mut options, replaced.as_ref()),
    )?;
    let written = fill(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let written = written.and_then(|()| disk::rename_over(&part, path));
    if written.is_err() {
        // The part is of no use to anyone; the error that matters is already in hand.
        let _ = fs::remove_file(&part);
    }
    written
}

/// Makes a hidden file in `folder` for what is not whole yet. Whatever is there is left alone: a
/// program that had our number may have left it, or somebody put it there to be written into.
fn new_part(folder: &Path, options: &mut OpenOptions) -> io::Result<(PathBuf, File)> {
    /// Two threads may write the same file, and each needs a part of its own.
    static WRITTEN: AtomicUsize = AtomicUsize::new(0);
    options.write(true).create_new(true);
    loop {
        let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
        let part = folder.join(format!(".{}-{number}{PART}", std::process::id()));
        match options.open(&part) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made.map(|file| (part, file)),
        }
    }
}

/// Has a file that `options` makes be for its owner only.
pub fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    disk::with_rights_of(options, None)
}

/// Makes the folder at `path` and those above it, as far as they are missing, for the person only.
pub fn private_folder(path: &Path) -> io::Result<()> {
    disk::private_folder(path)
}

/// Whether what is in the file is not on this computer: only its name is, and reading it has a
/// service on the network fetch it. Nothing does that on its own.
pub fn is_elsewhere(about: &Metadata) -> bool {
    cloud::is_elsewhere(about)
}

/// Gives the file at `from` the name `to`, over what has it, once all of it is on the disk: a
/// power cut leaves the old file or the new one, whole.
pub fn put_over(from: &Path, to: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    // Some systems have only somebody who may write see to it that a file is on the disk.
    let file = disk::open(options.read(true).write(true), from);
    let file = file.or_else(|_| disk::open(OpenOptions::new().read(true), from));
    file?.sync_all()?;
    disk::rename_over(from, to)
}

/// Whether `words` are somewhere in the plain file at `path`, however long it is.
pub fn holds(path: &Path, words: &[u8]) -> bool {
    const AT_ONCE: usize = 1 << 20;
    let Some(file) = open_plain(path) else {
        return false;
    };
    let mut read = Vec::new();
    loop {
        // The end of what was read before stays, for words that go across.
        read.drain(..read.len().saturating_sub(words.len()));
        match (&file).take(AT_ONCE as u64).read_to_end(&mut read) {
            Ok(0) | Err(_) => return false,
            Ok(_) if memchr::memmem::find(&read, words).is_some() => return true,
            Ok(_) => {}
        }
    }
}

/// Saves `value` as JSON, whole or not at all. People keep their settings elsewhere and link to
/// them: the link stays one. A file that is there and cannot be read is left as it is, as nobody
/// can have seen what would be lost, and so is a damaged one of which no copy can be kept.
pub fn save_json<T: Serialize + DeserializeOwned>(path: &Path, value: &T) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    match load_json::<T>(&path) {
        Loaded::Missing if path.exists() => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "It can't be read, so it was left as it is",
            ));
        }
        Loaded::Damaged(Err(error), _) => {
            let why = crate::say::error(&error);
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "It is damaged and no copy of it can be kept, so it was left as it is: {why}"
                ),
            ));
        }
        _ => {}
    }
    write_whole(&path, &serde_json::to_vec_pretty(value)?)
}

/// Which writing of a file it is. Every one of ours makes a new file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp(Option<(u64, u64, i64, i64)>);

impl Stamp {
    /// That of the file which is at `path` now.
    pub fn of(path: &Path) -> Self {
        Self(fs::metadata(path).ok().map(|about| disk::stamp(&about)))
    }

    /// Whether there was a file.
    pub fn is_some(self) -> bool {
        self.0.is_some()
    }
}

/// How long writing waits for another window that writes. That takes some milliseconds, so one
/// that needs longer hangs, and must not keep this one from closing.
const PATIENCE: Duration = Duration::from_secs(1);

/// Waits until no other window writes in `folder`; the turn ends when the file is dropped. Where
/// folders cannot be locked there is none.
pub fn turn(folder: &Path) -> Option<File> {
    let begun = Instant::now();
    loop {
        match disk::lock_folder(folder) {
            Ok(held) => return Some(held),
            Err(TryLockError::WouldBlock) if begun.elapsed() < PATIENCE => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

/// What was in a file of ours.
#[derive(Debug)]
pub enum Loaded<T> {
    /// It was read.
    Read(T),
    /// There is no such file.
    Missing,
    /// It is damaged. A copy was kept under this name, or why there is none, and the words say what
    /// is wrong.
    Damaged(io::Result<PathBuf>, String),
}

impl<T: Default> Loaded<T> {
    /// The value, or the default one.
    pub fn or_default(self) -> T {
        match self {
            Self::Read(value) => value,
            Self::Missing | Self::Damaged(..) => T::default(),
        }
    }
}

/// Reads JSON. A file that cannot be understood is copied aside before anything can write over
/// it, so nothing the person made is lost to a mistake in it.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> Loaded<T> {
    let Some(mut file) = open_plain(path) else {
        return Loaded::Missing;
    };
    let mut bytes = Vec::new();
    if (&file).take(LARGEST_OWN).read_to_end(&mut bytes).is_err() {
        return Loaded::Missing;
    }
    match serde_json::from_slice(&bytes) {
        Ok(value) => Loaded::Read(value),
        Err(error) => Loaded::Damaged(keep_aside(path, &mut file), error.to_string()),
    }
}

/// Copies the `file` that was read from `path`, and not what has that name by now: another window
/// may have written it anew, and its copy of the damaged one would be lost.
fn keep_aside(path: &Path, file: &mut File) -> io::Result<PathBuf> {
    let aside = ending_in(path, ".bak");
    file.rewind()?;
    make_whole(&aside, |copy| io::copy(file, copy).map(drop))?;
    Ok(aside)
}

/// Copies the file at `path` beside itself, with `ending` after its name, unless such a copy is
/// there. A file that is not there needs none.
pub fn keep_once(path: &Path, ending: &str) -> io::Result<()> {
    let aside = ending_in(path, ending);
    if aside.exists() || !path.exists() {
        return Ok(());
    }
    copy_whole(path, &aside)
}

fn ending_in(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// Copies a file of ours, whole or not at all.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let mut from = open_plain(from).ok_or(io::ErrorKind::NotFound)?;
    make_whole(to, |copy| io::copy(&mut from, copy).map(drop))
}

/// A name for `name` in `folder` that nothing there has: "name (1).ext", "name (2).ext".
/// Made of the name's own bytes, so one that is not UTF-8 keeps them.
pub fn free_name(folder: &Path, name: &OsStr) -> PathBuf {
    let taken = |path: &Path| fs::symlink_metadata(path).is_ok();
    let first = folder.join(name);
    if !taken(&first) {
        return first;
    }
    let bytes = name.as_encoded_bytes();
    let (stem, rest) = bytes.split_at(crate::names::number_at(bytes));
    let mut number = 1_u64;
    loop {
        let mut next = stem.to_vec();
        next.extend_from_slice(format!(" ({number})").as_bytes());
        next.extend_from_slice(rest);
        let path = folder.join(crate::names::from_bytes(next));
        if !taken(&path) {
            return path;
        }
        number += 1;
    }
}

/// Moves `from` to `to` only if nothing is at `to`. The kernel checks and moves in one step, so
/// another program cannot put a file there in between and lose it. A file system without that
/// (some FUSE and network ones) gets the check, then the move.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    disk::rename_new(from, to)
}

/// Swaps two paths in one step, where the file system can.
pub fn swap(a: &Path, b: &Path) -> io::Result<()> {
    disk::swap(a, b)
}

/// Puts the file at `new` where the one at `old` is, which gets the name `aside`. No other file
/// may have that. It is one step where the file system can, and when it fails, `old` is where it
/// was. The systems that give a file its rights by its name have the new one take over those of
/// the old one, with its attributes and the time it was made.
pub fn take_place(new: &Path, old: &Path, aside: &Path) -> io::Result<()> {
    disk::take_place(new, old, aside)
}

/// Whether this person may write to the file at `path`, or make files in the folder there.
pub fn may_write(path: &Path) -> bool {
    disk::may_write(path)
}

/// Whether the file that `about` is of belongs to this person. Where nobody else can write to the
/// folders of a person, all that is in them does.
pub fn is_ours(about: &Metadata) -> bool {
    disk::is_ours(about)
}

/// `rights` with that of the owner to change the file, or what is in the folder.
pub fn writable(rights: &Permissions) -> Permissions {
    disk::writable(rights)
}

/// Whether a program made it to be talked to at.
pub fn is_socket(kind: FileType) -> bool {
    disk::is_socket(kind)
}

/// Whether another program has the file, and it may be free in a moment.
pub fn is_in_use(error: &io::Error) -> bool {
    disk::is_in_use(error)
}

/// Makes the folder at `path` for the person only, never one that is there.
pub fn new_private_folder(path: &Path) -> io::Result<()> {
    disk::new_private_folder(path)
}

/// Which of the things that a disk keeps of a file besides its bytes, name, dates and rights go to
/// another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attributes {
    /// All of them, for one that takes its place.
    All,
    /// Those that a copy has: not the system's policy and not the moment it was made. A copy out
    /// of `~/.ssh` that kept its `SELinux` label could be refused to the program that reads it in
    /// its new place, so it is labelled for the folder it lands in, as with `cp`.
    OfACopy,
    /// What people and programs wrote on it, for one whose owner or group is another: an access
    /// list was meant for those.
    Tags,
}

/// Gives `to` what the disk keeps of `from` besides its bytes, name, dates and rights: tags, and
/// where it came from. What the disk of `to` cannot keep is left behind.
pub fn copy_attributes(from: &File, to: &File, which: Attributes) {
    disk::copy_attributes(from, to, which);
}

/// Opens the file at `path` so that reading it asks the disk: what is in memory would only say
/// what was meant to be written. It is read in whole pages, into memory that begins at one.
pub fn from_the_disk(path: &Path) -> io::Result<File> {
    disk::from_the_disk(path)
}

/// Reads all of `into` from the place `at` of a file.
pub fn read_exact_at(file: &File, mut into: &mut [u8], mut at: u64) -> io::Result<()> {
    while !into.is_empty() {
        match read_at(file, into, at) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => {
                into = into.split_at_mut(read).1;
                at += read as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Reads from the place `at` of a file, whatever other threads read of it meanwhile. Gives how
/// much it was: less than asked for at the end, or at any time.
pub fn read_at(file: &File, into: &mut [u8], at: u64) -> io::Result<usize> {
    disk::read_at(file, into, at)
}

/// A disk, or anything else, that is mounted at `path` or somewhere below it.
///
/// Whoever deletes a folder with a tool that does not look would empty that disk as well.
pub fn mounted_within(path: &Path) -> Option<PathBuf> {
    find_mounted(path, |_, _| true)
}

/// The same without `path` itself, for whoever means that disk with what is on it.
pub fn mounted_below(path: &Path) -> Option<PathBuf> {
    find_mounted(path, |point, real| point != real)
}

fn find_mounted(path: &Path, counts: impl Fn(&Path, &Path) -> bool) -> Option<PathBuf> {
    // The list has paths without links. The last name is the thing itself, link or not.
    let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
    let real = match (folder, path.file_name()) {
        (Some(folder), Some(name)) => folder.join(name),
        _ => path.to_owned(),
    };
    let points = crate::mounts::all().into_iter().map(|mount| mount.path);
    points
        .into_iter()
        .find(|point| point.starts_with(&real) && counts(point, &real))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("maia-files-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_taken_name_gets_a_number_before_its_extension() {
        let at = folder("free");
        for name in ["a.txt", "a (1).txt", ".rc", "plain"] {
            fs::write(at.join(name), "").unwrap();
        }
        let free = |name: &str| {
            free_name(&at, OsStr::new(name))
                .file_name()
                .unwrap()
                .to_owned()
        };
        assert_eq!(free("a.txt"), "a (2).txt");
        assert_eq!(free(".rc"), ".rc (1)");
        assert_eq!(free("plain"), "plain (1)");
        assert_eq!(free("new.txt"), "new.txt");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn words_are_found_across_two_reads() {
        let at = folder("holds");
        let path = at.join("program");
        for before in [0, (1 << 20) - 3, 1 << 20, 3 << 20] {
            let mut bytes = vec![b'x'; before];
            bytes.extend(b"maia");
            fs::write(&path, bytes).unwrap();
            assert!(holds(&path, b"maia"), "{before}");
            assert!(!holds(&path, b"maiam"));
        }
        assert!(!holds(&at, b"maia"));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn of_two_who_write_a_file_at_once_one_is_there_whole() {
        let at = folder("twice");
        let path = at.join("it");
        std::thread::scope(|threads| {
            for letter in *b"abcd" {
                let path = &path;
                threads.spawn(move || {
                    for _ in 0..20 {
                        write_whole(path, &vec![letter; 20_000]).unwrap();
                    }
                });
            }
        });
        let read = fs::read(&path).unwrap();
        assert!(read.len() == 20_000 && read.iter().all(|one| Some(one) == read.first()));
        assert_eq!(
            fs::read_dir(&at).unwrap().count(),
            1,
            "nothing is left over"
        );
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn what_waits_under_the_name_of_a_part_is_not_written_into() {
        let at = folder("planted");
        let theirs = at.join("theirs");
        fs::write(&theirs, "theirs").unwrap();
        // Other tests write as well, so which number is next cannot be told.
        for number in 0..1_000 {
            let part = at.join(format!(".{}-{number}{PART}", std::process::id()));
            fs::hard_link(&theirs, part).unwrap();
        }
        write_whole(&at.join("ours"), b"ours").unwrap();
        assert_eq!(fs::read_to_string(at.join("ours")).unwrap(), "ours");
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
        assert_eq!(fs::read_dir(&at).unwrap().count(), 1_002);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let at = folder("damaged");
        let path = at.join("x.json");
        fs::write(&path, "{oops").unwrap();
        let Loaded::Damaged(aside, _) = load_json::<Vec<u8>>(&path) else {
            panic!("it was understood");
        };
        assert_eq!(fs::read_to_string(aside.unwrap()).unwrap(), "{oops");
        assert!(matches!(
            load_json::<Vec<u8>>(&at.join("none")),
            Loaded::Missing
        ));
        fs::remove_dir_all(at).unwrap();
    }

    /// What another window writes while one reads the file, and what makes no sense in it.
    struct Overtaken;

    impl<'de> serde::Deserialize<'de> for Overtaken {
        fn deserialize<D: serde::Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
            let at =
                std::env::temp_dir().join(format!("maia-files-{}-overtaken", std::process::id()));
            write_whole(&at.join("x.json"), b"[1]").unwrap();
            Err(serde::de::Error::custom("oops"))
        }
    }

    #[test]
    fn a_damaged_file_that_is_written_anew_meanwhile_is_kept_as_it_was() {
        let at = folder("overtaken");
        let path = at.join("x.json");
        fs::write(&path, "{oops").unwrap();
        let Loaded::Damaged(aside, _) = load_json::<Overtaken>(&path) else {
            panic!("it was understood");
        };
        assert_eq!(fs::read_to_string(aside.unwrap()).unwrap(), "{oops");
        assert_eq!(fs::read_to_string(&path).unwrap(), "[1]");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_damaged_file_is_not_written_over_when_no_copy_can_be_kept() {
        let at = folder("no-copy");
        let path = at.join("x.json");
        fs::write(&path, "{oops").unwrap();
        // A folder has the name.
        let aside = at.join("x.json.bak");
        fs::create_dir(&aside).unwrap();
        let refused = save_json(&path, &vec![1_u8]).unwrap_err().to_string();
        assert!(refused.starts_with("It is damaged"), "{refused}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{oops");
        assert_eq!(fs::read_dir(&at).unwrap().count(), 2);
        fs::remove_dir(&aside).unwrap();
        save_json(&path, &vec![1_u8]).unwrap();
        assert_eq!(fs::read_to_string(&aside).unwrap(), "{oops");
        assert!(matches!(load_json::<Vec<u8>>(&path), Loaded::Read(v) if v == [1]));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_copy_that_is_kept_once_stays_the_first() {
        let at = folder("once");
        let path = at.join("x.json");
        keep_once(&path, ".first").unwrap();
        assert_eq!(fs::read_dir(&at).unwrap().count(), 0);
        for text in ["one", "two"] {
            fs::write(&path, text).unwrap();
            keep_once(&path, ".first").unwrap();
        }
        assert_eq!(fs::read_to_string(at.join("x.json.first")).unwrap(), "one");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn writing_leaves_no_part_behind() {
        let at = folder("whole");
        let path = at.join("deep/settings.json");
        save_json(&path, &vec![1, 2]).unwrap();
        save_json(&path, &vec![3]).unwrap();
        assert!(matches!(load_json::<Vec<u8>>(&path), Loaded::Read(v) if v == [3]));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_new_name_is_never_a_taken_one() {
        let at = folder("names");
        let (one, two) = (at.join("one"), at.join("two"));
        fs::write(&one, "1").unwrap();
        fs::write(&two, "2").unwrap();
        let taken = rename_new(&one, &two).unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&two).unwrap(), "2");
        rename_new(&one, &at.join("three")).unwrap();
        put_over(&at.join("three"), &two).unwrap();
        assert_eq!(fs::read_to_string(&two).unwrap(), "1");
        // Only the case differs: the same file, where that counts for nothing.
        rename_new(&two, &at.join("TWO")).unwrap();
        let names = fs::read_dir(&at)
            .unwrap()
            .map(|one| one.unwrap().file_name());
        assert_eq!(names.collect::<Vec<_>>(), ["TWO"]);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_file_takes_the_place_of_another_one_which_is_kept() {
        let at = folder("place");
        let [new, old, aside] = ["new", "old", "aside"].map(|name| at.join(name));
        fs::write(&new, "2").unwrap();
        fs::write(&old, "1").unwrap();
        take_place(&new, &old, &aside).unwrap();
        let read = |path: &Path| fs::read_to_string(path).unwrap();
        assert_eq!((read(&old), read(&aside)), ("2".into(), "1".into()));
        assert!(!new.exists());
        assert!(take_place(&new, &old, &at.join("other")).is_err());
        assert_eq!(read(&old), "2", "without a new one nothing changes");
        assert_eq!(fs::read_dir(&at).unwrap().count(), 2);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_file_is_read_from_any_place() {
        let at = folder("read");
        let path = at.join("digits");
        fs::write(&path, "0123456789").unwrap();
        let file = File::open(&path).unwrap();
        let mut some = [0; 4];
        assert_eq!(read_at(&file, &mut some, 8).unwrap(), 2);
        assert_eq!(some, *b"89\0\0");
        assert_eq!(read_at(&file, &mut some, 2).unwrap(), 4);
        assert_eq!(some, *b"2345");
        read_exact_at(&file, &mut some, 6).unwrap();
        assert_eq!(some, *b"6789");
        assert!(read_exact_at(&file, &mut some, 7).is_err());
        assert_eq!(read_at(&file, &mut some, 99).unwrap(), 0);
        drop(file);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_folder_has_one_turn_at_a_time() {
        let at = folder("turn");
        let first = turn(&at).unwrap();
        let begun = Instant::now();
        assert!(turn(&at).is_none());
        assert!(begun.elapsed() >= PATIENCE);
        drop(first);
        assert!(turn(&at).is_some());
        assert_eq!(fs::read_dir(&at).unwrap().count(), 0, "nothing is left");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_stamp_tells_two_writings_apart() {
        let path = folder("stamp").join("x");
        assert!(!Stamp::of(&path).is_some());
        write_whole(&path, b"one").unwrap();
        let first = Stamp::of(&path);
        assert_eq!(first, Stamp::of(&path));
        std::thread::sleep(Duration::from_millis(20));
        write_whole(&path, b"two").unwrap();
        assert_ne!(first, Stamp::of(&path));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
