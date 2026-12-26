//! Reading and writing files so that a crash, a full disk or a strange file does no harm.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The largest file of ours that is read back. They are a few hundred kilobytes at most.
const LARGEST_OWN: u64 = 64 << 20;

/// `path` opened for reading when it is a plain file (links are followed), else `None`.
///
/// Opened without waiting: a named pipe opened the usual way blocks until something writes to
/// it, which would hang the worker for good.
pub fn open_plain(path: &Path) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    file.metadata().ok()?.is_file().then_some(file)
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
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let mode = fs::metadata(path).map_or(0o600, |about| about.permissions().mode() & 0o777);
    let mut name = path
        .file_name()
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_owned();
    name.push(format!(".{}.part", std::process::id()));
    let part = folder.join(name);
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&part, path)
    })();
    if written.is_err() {
        // The part is of no use to anyone; the error that matters is already in hand.
        let _ = fs::remove_file(&part);
    }
    written
}

/// Gives the file at `from` the name `to`, over what has it, once all of it is on the disk: a
/// power cut leaves the old file or the new one, whole.
pub fn put_over(from: &Path, to: &Path) -> io::Result<()> {
    let mut file = OpenOptions::new();
    let file = file
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC);
    file.open(from)?.sync_all()?;
    fs::rename(from, to)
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
/// can have seen what would be lost.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if read_start(&path, LARGEST_OWN).is_none() && path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "It can't be read, so it was left as it is",
        ));
    }
    write_whole(&path, &serde_json::to_vec_pretty(value)?)
}

/// Which writing of a file it is. Every one of ours makes a new file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp(Option<(u64, u64, i64, i64)>);

impl Stamp {
    /// That of the file which is at `path` now.
    pub fn of(path: &Path) -> Self {
        let about = fs::metadata(path).ok();
        Self(about.map(|it| (it.ino(), it.len(), it.mtime(), it.mtime_nsec())))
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
    let folder = File::open(folder).ok()?;
    let begun = Instant::now();
    loop {
        match folder.try_lock() {
            Ok(()) => return Some(folder),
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
    /// It is damaged. A copy was kept under this name, and the words say what is wrong.
    Damaged(PathBuf, String),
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
    let Some(bytes) = read_start(path, LARGEST_OWN) else {
        return Loaded::Missing;
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Loaded::Read(value),
        Err(error) => {
            let mut aside = path.as_os_str().to_owned();
            aside.push(".bak");
            let aside = PathBuf::from(aside);
            let _ = fs::copy(path, &aside);
            Loaded::Damaged(aside, error.to_string())
        }
    }
}

/// A name for `name` in `folder` that nothing there has: "name (1).ext", "name (2).ext".
/// Made of the name's own bytes, so one that is not UTF-8 keeps them.
pub fn free_name(folder: &Path, name: &OsStr) -> PathBuf {
    let taken = |path: &Path| fs::symlink_metadata(path).is_ok();
    let first = folder.join(name);
    if !taken(&first) {
        return first;
    }
    let bytes = name.as_bytes();
    let (stem, rest) = bytes.split_at(crate::names::number_at(bytes));
    let mut number = 1_u64;
    loop {
        let mut next = stem.to_vec();
        next.extend_from_slice(format!(" ({number})").as_bytes());
        next.extend_from_slice(rest);
        let path = folder.join(OsString::from_vec(next));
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
    use rustix::io::Errno;
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        Err(error) => Err(error.into()),
    }
}

/// Swaps two paths in one step, where the file system can.
pub fn swap(a: &Path, b: &Path) -> io::Result<()> {
    Ok(renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE)?)
}

/// A disk, or anything else, that is mounted at `path` or somewhere below it.
///
/// Whoever deletes a folder with a tool that does not look would empty that disk as well.
pub fn mounted_within(path: &Path) -> Option<PathBuf> {
    // The list has paths without links. The last name is the thing itself, link or not.
    let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
    let real = match (folder, path.file_name()) {
        (Some(folder), Some(name)) => folder.join(name),
        _ => path.to_owned(),
    };
    let list = read_start(Path::new("/proc/self/mountinfo"), 16 << 20)?;
    let points = list.split(|&byte| byte == b'\n');
    let points = points.filter_map(|line| line.split(|&byte| byte == b' ').nth(4));
    let mut points = points.map(|point| PathBuf::from(OsString::from_vec(plain(point))));
    points.find(|point| point.starts_with(&real))
}

/// A path as the kernel lists it, where a space is written "\040".
fn plain(listed: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(listed.len());
    let mut rest = listed;
    while let Some((&byte, after)) = rest.split_first() {
        let digits = after.get(..3).filter(|_| byte == b'\\');
        let code = digits
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        plain.push(code.unwrap_or(byte));
        rest = code.and_then(|_| after.get(3..)).unwrap_or(after);
    }
    plain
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
    fn a_dangling_link_counts_as_taken() {
        let at = folder("link");
        std::os::unix::fs::symlink("nowhere", at.join("x")).unwrap();
        assert_eq!(free_name(&at, OsStr::new("x")), at.join("x (1)"));
        fs::write(at.join("y"), "y").unwrap();
        assert!(rename_new(&at.join("y"), &at.join("x")).is_err());
        assert_eq!(fs::read_to_string(at.join("y")).unwrap(), "y");
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn writing_keeps_permissions_and_leaves_no_part_behind() {
        let at = folder("whole");
        let path = at.join("deep/settings.json");
        save_json(&path, &vec![1, 2]).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        save_json(&path, &vec![3]).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert!(matches!(load_json::<Vec<u8>>(&path), Loaded::Read(v) if v == [3]));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn settings_kept_elsewhere_are_written_there() {
        let at = folder("linked");
        let real = at.join("dotfiles.json");
        let link = at.join("settings.json");
        fs::write(&real, "[1]").unwrap();
        std::os::unix::fs::symlink("dotfiles.json", &link).unwrap();
        save_json(&link, &vec![2]).unwrap();
        assert!(link.is_symlink());
        assert!(matches!(load_json::<Vec<u8>>(&real), Loaded::Read(v) if v == [2]));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let at = folder("unreadable");
        let path = at.join("settings.json");
        // Whoever may do anything can read every file, but nobody a pipe as one.
        rustix::fs::mknodat(CWD, &path, rustix::fs::FileType::Fifo, 0o600.into(), 0).unwrap();
        assert!(matches!(load_json::<Vec<u8>>(&path), Loaded::Missing));
        assert!(save_json(&path, &vec![1]).is_err());
        assert!(!fs::metadata(&path).unwrap().is_file());
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn what_does_not_reach_the_disk_replaces_nothing() {
        let at = folder("over");
        let (new, old) = (at.join("new"), at.join("old"));
        fs::write(&old, "old").unwrap();
        // A pipe can be given a name, but not be brought to a disk.
        rustix::fs::mknodat(CWD, &new, rustix::fs::FileType::Fifo, 0o600.into(), 0).unwrap();
        assert!(put_over(&new, &old).is_err());
        assert_eq!(fs::read_to_string(&old).unwrap(), "old");
        fs::remove_file(&new).unwrap();
        fs::write(&new, "new").unwrap();
        put_over(&new, &old).unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), "new");
        assert!(!new.exists());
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
    fn a_damaged_file_is_kept_aside() {
        let at = folder("damaged");
        let path = at.join("x.json");
        fs::write(&path, "{oops").unwrap();
        let Loaded::Damaged(aside, _) = load_json::<Vec<u8>>(&path) else {
            panic!("it was understood");
        };
        assert_eq!(fs::read_to_string(aside).unwrap(), "{oops");
        assert!(matches!(
            load_json::<Vec<u8>>(&at.join("none")),
            Loaded::Missing
        ));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn what_is_mounted_below_a_folder_is_found() {
        assert_eq!(plain(b"/media/a\\040b\\134c\\9"), b"/media/a b\\c\\9");
        assert_eq!(mounted_within(Path::new("/proc")), Some("/proc".into()));
        let at = folder("mounts");
        std::os::unix::fs::symlink("/", at.join("top")).unwrap();
        // Through a link to the folder above, but not through one that is itself meant.
        let proc = at.join("top/proc");
        assert_eq!(mounted_within(&proc), Some("/proc".into()));
        assert_eq!(mounted_within(&at.join("top")), None);
        assert_eq!(mounted_within(&at), None);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_pipe_is_not_waited_for() {
        let at = folder("pipe");
        let pipe = at.join("p");
        rustix::fs::mknodat(CWD, &pipe, rustix::fs::FileType::Fifo, 0o600.into(), 0).unwrap();
        assert!(open_plain(&pipe).is_none());
        assert!(open_plain(&at).is_none());
        fs::remove_dir_all(at).unwrap();
    }
}
