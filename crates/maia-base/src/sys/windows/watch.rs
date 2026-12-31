//! Being told what is done in folders. Each has a request open with the system, which answers all
//! of them in one place.
//!
//! An open folder shares everything, and still nothing above it can be renamed, moved, thrown away
//! or taken out. So whoever does that has the watchers step [`aside`] meanwhile.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Components, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION, FILE_ACTION_MODIFIED, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_CREATION,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{
    CancelIoEx, CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED,
    PostQueuedCompletionStatus,
};
use windows::Win32::System::Threading::INFINITE;

use super::wide;
use crate::watch::Told;
use crate::work::lock;

/// Words that the names of one answer have room in. With more done at once the system tells only
/// that something was.
const ROOM: usize = 4 << 10;
/// The key of the message that ends the waiting. Requests are numbered from 0 on.
const END: usize = usize::MAX;
/// How long the system may take to give back what it was lent.
const PATIENCE: Duration = Duration::from_secs(1);

/// What the system is lent while a request is open. It stays where it is until the answer came.
struct Loan {
    overlapped: OVERLAPPED,
    names: [u32; ROOM],
}

/// A folder with a request open, or with an answer that nobody took yet.
struct Folder {
    /// What it is called to whoever watches.
    number: i32,
    /// Where it was when it was asked for, as [`wide::plain`] writes it.
    path: PathBuf,
    /// `None` once it stepped aside. The request is answered then too.
    open: Option<File>,
    /// From [`Box::into_raw`].
    loan: *mut Loan,
    /// Nobody wants to know of it any more, and it goes with the answer.
    is_leaving: bool,
}

// SAFETY: the loan belongs to the folder alone, and whoever has the lock around the folders.
unsafe impl Send for Folder {}

/// Has the system tell what is done in folders.
#[derive(Debug)]
pub struct Watcher(Arc<Shared>);

struct Shared {
    port: OwnedHandle,
    folders: Mutex<Folders>,
}

#[derive(Default)]
struct Folders {
    /// By the number of the request. A folder that was let go of and came back has another, as the
    /// answer to the old request may still be on its way.
    open: HashMap<usize, Folder>,
    requests: usize,
    next: i32,
    /// Those that have stepped aside, by their own numbers.
    aside: HashMap<i32, PathBuf>,
    /// Those that came back, and whether they are watched again: what happened to them meanwhile
    /// nobody knows.
    back: Vec<(i32, bool)>,
}

/// Every watcher there is.
static ALL: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// Keeps the watchers away from a folder.
#[derive(Debug)]
pub(crate) struct Aside(Vec<(Weak<Shared>, Vec<i32>)>);

/// Closes all that is watched at `path` and below it, until what this gives is dropped. Then they
/// are watched again where they still are, and are told to have changed.
pub(crate) fn aside(path: &Path) -> Aside {
    let all: Vec<Arc<Shared>> = {
        let mut all = lock(&ALL);
        all.retain(|watcher| watcher.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    };
    let path = wide::plain(path);
    let step = |watcher: &Arc<Shared>| (Arc::downgrade(watcher), watcher.step_aside(&path));
    Aside(all.iter().map(step).collect())
}

/// The names from `top` on to `path`, if that is there or below it. The system does not care for
/// the case of names.
fn below<'a>(path: &'a Path, top: &Path) -> Option<Components<'a>> {
    let mut names = path.components();
    let same = |one: Component<'_>, other: Component<'_>| {
        one.as_os_str().eq_ignore_ascii_case(other.as_os_str())
    };
    top.components()
        .all(|name| names.next().is_some_and(|own| same(own, name)))
        .then_some(names)
}

impl Drop for Aside {
    fn drop(&mut self) {
        for (watcher, numbers) in &self.0 {
            if let Some(watcher) = watcher.upgrade() {
                watcher.come_back(numbers);
            }
        }
    }
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Shared").field(&self.port).finish()
    }
}

impl Watcher {
    /// Watches nothing yet.
    pub fn new() -> io::Result<Self> {
        // SAFETY: this makes a new port, which is nobody else's.
        let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, None, 0, 1) }
            .map_err(|error| wide::error(&error))?;
        let shared = Arc::new(Shared {
            // SAFETY: as above.
            port: unsafe { OwnedHandle::from_raw_handle(port.0) },
            folders: Mutex::default(),
        });
        lock(&ALL).push(Arc::downgrade(&shared));
        Ok(Self(shared))
    }

    /// Watches the folder at `path` too, and gives its number, which may be the one that it has
    /// by another path. Something may be told of it before this answers. A disk that does not
    /// answer keeps whoever asks.
    pub fn add(&self, path: &Path) -> io::Result<i32> {
        let open = open(path)?;
        let mut folders = lock(&self.0.folders);
        let number = folders.next;
        folders.next += 1;
        self.0.watch(&mut folders, number, path, open)?;
        Ok(number)
    }

    /// Lets go of the folder of this number.
    pub fn remove(&self, number: i32) {
        let mut folders = lock(&self.0.folders);
        folders.aside.remove(&number);
        for folder in folders.open.values_mut() {
            if folder.number == number {
                folder.leave();
            }
        }
    }

    /// Waits until something is told, [`end`](Self::end) is called or `longest` has passed. An
    /// error means that nothing will be told any more.
    pub fn wait(
        &self,
        longest: Option<Duration>,
        tell: &mut dyn FnMut(Told<'_>),
    ) -> io::Result<()> {
        let answer = self.0.answer(longest)?;
        let back = std::mem::take(&mut lock(&self.0.folders).back);
        for (number, is_watched) in back {
            tell(if is_watched {
                Told::In(number, None)
            } else {
                Told::Gone(number)
            });
        }
        let Some((request, length)) = answer else {
            return Ok(());
        };
        let (mut names, mut others) = (Vec::new(), Vec::new());
        let (number, is_gone);
        {
            let mut folders = lock(&self.0.folders);
            let Some(folder) = take(&mut folders, request) else {
                return Ok(());
            };
            number = folder.number;
            if let Some(length) = length {
                names = folder.told(length);
                others = folders.moved(&folder.path, &names);
            }
            // One that failed is not asked again, or a share that went away would fail for ever.
            is_gone = length.is_none() || folder.ask().is_err();
            if is_gone {
                folder.close();
            } else {
                folders.open.insert(request, folder);
            }
        }
        if is_gone {
            tell(Told::Gone(number));
            names.clear();
        } else if names.is_empty() {
            tell(Told::In(number, None));
        }
        for (_, name) in &names {
            tell(Told::In(number, Some(name)));
        }
        for number in others {
            tell(Told::In(number, None));
        }
        Ok(())
    }

    /// Has whoever waits stop waiting.
    pub fn end(&self) {
        self.0.call();
    }

    /// Whether nothing was told that nobody has taken yet, as far as the system says.
    pub fn is_quiet(&self) -> bool {
        true
    }
}

/// It shares everything, so that it can go itself.
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).0)
        .open(wide::whole(path)?)
}

impl Shared {
    fn port(&self) -> HANDLE {
        HANDLE(self.port.as_raw_handle())
    }

    /// Has whoever waits look around.
    fn call(&self) {
        // SAFETY: the port is open, and the message carries no address.
        let _ = unsafe { PostQueuedCompletionStatus(self.port(), 0, END, None) };
    }

    /// Asks what is done in the folder that is `open`, from now on.
    fn watch(&self, folders: &mut Folders, number: i32, path: &Path, open: File) -> io::Result<()> {
        let request = folders.requests;
        // SAFETY: both are open, and the answers carry the number of the request.
        unsafe {
            CreateIoCompletionPort(HANDLE(open.as_raw_handle()), Some(self.port()), request, 0)
        }
        .map_err(|error| wide::error(&error))?;
        let loan = Box::new(Loan {
            overlapped: OVERLAPPED::default(),
            names: [0; ROOM],
        });
        let folder = Folder {
            number,
            path: wide::plain(path),
            open: Some(open),
            loan: Box::into_raw(loan),
            is_leaving: false,
        };
        // A file is refused here.
        if let Err(error) = folder.ask() {
            folder.close();
            return Err(error);
        }
        folders.requests += 1;
        folders.open.insert(request, folder);
        Ok(())
    }

    /// Closes the folders at `path` and below it, and says which are to come back.
    fn step_aside(&self, path: &Path) -> Vec<i32> {
        let (mut numbers, mut closed) = (Vec::new(), Vec::new());
        let mut folders = lock(&self.folders);
        let Folders { open, aside, .. } = &mut *folders;
        for folder in open
            .values_mut()
            .filter(|it| below(&it.path, path).is_some())
        {
            let Some(file) = folder.open.take() else {
                continue;
            };
            closed.push(file);
            if !folder.is_leaving {
                aside.insert(folder.number, folder.path.clone());
                numbers.push(folder.number);
            }
        }
        drop(folders);
        // A disk far away may take its time for that.
        drop(closed);
        numbers
    }

    /// Watches those again that nobody has let go of meanwhile.
    fn come_back(&self, numbers: &[i32]) {
        if numbers.is_empty() {
            return;
        }
        for &number in numbers {
            let path = lock(&self.folders).aside.get(&number).cloned();
            // Its disk may take its time, so nobody is kept meanwhile.
            let open = path.as_deref().map(open);
            let mut folders = lock(&self.folders);
            let Some(path) = folders.aside.remove(&number) else {
                continue;
            };
            let open = open.and_then(Result::ok);
            let is_watched =
                open.is_some_and(|open| self.watch(&mut folders, number, &path, open).is_ok());
            folders.back.push((number, is_watched));
        }
        self.call();
    }

    /// The next answer: to which request, and how many bytes of names it has, unless it failed.
    fn answer(&self, longest: Option<Duration>) -> io::Result<Option<(usize, Option<usize>)>> {
        // Rounded up, so that nobody comes back a little early again and again.
        let whole = |longest: Duration| longest.as_nanos().div_ceil(1_000_000);
        let longest = longest.map_or(INFINITE, |longest| {
            u32::try_from(whole(longest)).unwrap_or(INFINITE - 1)
        });
        let (mut length, mut key) = (0, 0);
        let mut overlapped = std::ptr::null_mut();
        // SAFETY: the port is open, and all that is written to are live locals.
        let got = unsafe {
            GetQueuedCompletionStatus(
                self.port(),
                &raw mut length,
                &raw mut key,
                &raw mut overlapped,
                longest,
            )
        };
        let got = got.map_err(|error| wide::error(&error));
        let is_answer = got.is_ok();
        let late = Some(WAIT_TIMEOUT.0 as i32);
        match got {
            // A request that failed or was called off comes back too.
            _ if !overlapped.is_null() => {}
            Err(error) if error.raw_os_error() != late => return Err(error),
            _ => return Ok(None),
        }
        let length = is_answer.then_some(length as usize);
        Ok(Some((key, length)))
    }
}

impl Folders {
    /// Those that are watched where `names` in the folder at `top` came or went, and below. The
    /// system says nothing of it to a folder that is renamed or taken away itself.
    fn moved(&self, top: &Path, names: &[(FILE_ACTION, OsString)]) -> Vec<i32> {
        // One that is written to is told of that itself.
        let names = names
            .iter()
            .filter(|(done, _)| *done != FILE_ACTION_MODIFIED);
        let names: HashSet<OsString> = names.map(|(_, name)| name.to_ascii_lowercase()).collect();
        if names.is_empty() {
            return Vec::new();
        }
        let is_moved = |folder: &&Folder| {
            let name = below(&folder.path, top).and_then(|mut names| names.next());
            name.is_some_and(|name| names.contains(&name.as_os_str().to_ascii_lowercase()))
        };
        let open = self.open.values().filter(|it| !it.is_leaving);
        open.filter(is_moved).map(|it| it.number).collect()
    }
}

/// Takes the folder whose request was answered out, unless it was only waiting to go.
fn take(folders: &mut MutexGuard<'_, Folders>, request: usize) -> Option<Folder> {
    let folder = folders.open.remove(&request)?;
    if folder.is_leaving || folder.open.is_none() {
        folder.close();
        return None;
    }
    Some(folder)
}

impl Folder {
    /// Asks what is done in it from now on. What was done since the last answer is told as well.
    fn ask(&self) -> io::Result<()> {
        let open = self.open.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let of = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_CREATION;
        // SAFETY: no request is open, so the loan is ours. The system has it from here until its
        // answer is taken, and it is not moved or freed before that.
        unsafe {
            (*self.loan).overlapped = OVERLAPPED::default();
            ReadDirectoryChangesW(
                HANDLE(open.as_raw_handle()),
                (&raw mut (*self.loan).names).cast(),
                size_of::<[u32; ROOM]>() as u32,
                false,
                of,
                None,
                Some(&raw mut (*self.loan).overlapped),
                None,
            )
        }
        .map_err(|error| wide::error(&error))
    }

    /// What was done to which names, from an answer that has `length` bytes of that. Nothing is
    /// there when it was too much.
    fn told(&self, length: usize) -> Vec<(FILE_ACTION, OsString)> {
        // SAFETY: the request was answered, so the loan is ours until the next one.
        let words = unsafe { &(*self.loan).names };
        let bytes: Vec<u8> = words
            .iter()
            .take(length.div_ceil(4))
            .flat_map(|word| word.to_ne_bytes())
            .collect();
        Names(Some(&bytes)).collect()
    }

    /// Calls the open request off. The answer to that is still to come.
    fn leave(&mut self) {
        if std::mem::replace(&mut self.is_leaving, true) {
            return;
        }
        if let Some(open) = &self.open {
            // SAFETY: the folder is open, and the request, if it was not answered already, has
            // this address.
            let _ = unsafe {
                CancelIoEx(
                    HANDLE(open.as_raw_handle()),
                    Some(&raw const (*self.loan).overlapped),
                )
            };
        }
    }

    /// Closes it. No request may be open.
    fn close(self) {
        // SAFETY: it came from a box and nobody has it any more, as no request is open.
        drop(unsafe { Box::from_raw(self.loan) });
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        for folder in lock(&self.folders).open.values_mut() {
            folder.leave();
        }
        let begun = Instant::now();
        while !lock(&self.folders).open.is_empty() && begun.elapsed() < PATIENCE {
            if let Ok(Some((request, _))) = self.answer(Some(PATIENCE)) {
                take(&mut lock(&self.folders), request);
            }
        }
        // What the system did not give back is never freed: it may still write there.
    }
}

/// The names in an answer: the way to the next, what was done, the length and the name.
struct Names<'a>(Option<&'a [u8]>);

impl Iterator for Names<'_> {
    type Item = (FILE_ACTION, OsString);

    fn next(&mut self) -> Option<Self::Item> {
        let entry = self.0.take()?;
        let number = |at: usize| {
            let bytes = entry.get(at..at + 4)?.try_into().ok()?;
            Some(u32::from_le_bytes(bytes))
        };
        let (next, done, length) = (number(0)? as usize, number(4)?, number(8)? as usize);
        let name = entry.get(12..12 + length)?;
        if next > 0 {
            self.0 = entry.get(next..);
        }
        let letters = name.as_chunks().0.iter().copied().map(u16::from_le_bytes);
        let name = OsString::from_wide(&letters.collect::<Vec<_>>());
        Some((FILE_ACTION(done), name))
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;

    use windows::Win32::Storage::FileSystem::FILE_ACTION_REMOVED;

    use super::*;

    #[test]
    fn names_are_read_as_far_as_they_make_sense() {
        let entry = |next: u32, name: &str| {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut bytes = [next, 1, name.len() as u32].map(u32::to_le_bytes).concat();
            bytes.extend(name);
            bytes
        };
        let mut bytes = entry(16, "ab");
        bytes.extend(entry(0, "\u{e9}"));
        let names: Vec<_> = Names(Some(&bytes)).collect();
        assert_eq!(
            names,
            ["ab", "\u{e9}"].map(|it| (FILE_ACTION(1), it.into()))
        );
        bytes.truncate(27);
        assert_eq!(Names(Some(&bytes)).count(), 1);
        assert_eq!(Names(Some(&[])).count(), 0);
        assert_eq!(Names(Some(&entry(4000, "a"))).count(), 1);
    }

    #[test]
    fn a_path_is_in_a_folder_whatever_its_case() {
        let top = Path::new(r"C:\One\two");
        let is_in = |path: &str| below(&wide::plain(Path::new(path)), top).is_some();
        for path in [r"C:\One\two", r"c:\one\TWO\three", r"\\?\C:\One\two\x"] {
            assert!(is_in(path), "{path}");
        }
        for path in [r"C:\One", r"C:\One\twofold", r"D:\One\two"] {
            assert!(!is_in(path), "{path}");
        }
    }

    /// What is told until `is` finds what it waits for.
    fn until(watcher: &Watcher, is: impl Fn(i32, Option<&OsStr>) -> bool) {
        let (begun, mut found) = (Instant::now(), false);
        while !found {
            assert!(begun.elapsed() < Duration::from_secs(5), "it is not told");
            let longest = Some(Duration::from_millis(50));
            let mut tell = |told: Told<'_>| {
                if let Told::In(number, name) = told {
                    found |= is(number, name);
                }
            };
            watcher.wait(longest, &mut tell).unwrap();
        }
    }

    /// Writing to a file changes its folder too, and that one is told of the file already.
    #[test]
    fn only_what_comes_or_goes_is_handed_on() {
        let room = std::env::temp_dir().join(format!("maia-hand-on-{}", std::process::id()));
        fs::create_dir_all(room.join("Shown")).unwrap();
        let watcher = Watcher::new().unwrap();
        watcher.add(&room).unwrap();
        let shown = watcher.add(&room.join("Shown")).unwrap();
        let folders = lock(&watcher.0.folders);
        let path = wide::plain(&room);
        let moved = |done, name: &str| folders.moved(&path, &[(done, name.into())]);
        assert_eq!(moved(FILE_ACTION_REMOVED, "shown"), [shown]);
        assert_eq!(moved(FILE_ACTION_MODIFIED, "Shown"), [] as [i32; 0]);
        assert_eq!(moved(FILE_ACTION_REMOVED, "Show"), [] as [i32; 0]);
        drop(folders);
        drop(watcher);
        fs::remove_dir_all(room).unwrap();
    }

    #[test]
    fn whoever_stepped_aside_comes_back() {
        let room = std::env::temp_dir().join(format!("maia-aside-{}", std::process::id()));
        fs::create_dir_all(room.join("a/b")).unwrap();
        fs::create_dir_all(room.join("a/other")).unwrap();
        let watcher = Watcher::new().unwrap();
        let [b, other] =
            ["b", "other"].map(|name| watcher.add(&room.join("a").join(name)).unwrap());
        // Another program has a file open, so the folder stays where it is.
        fs::write(room.join("a/b/x"), "x").unwrap();
        let held = File::open(room.join("a/b/x")).unwrap();
        crate::files::rename_new(&room.join("a"), &room.join("c")).unwrap_err();
        drop(held);
        until(&watcher, |number, name| number == b && name.is_none());
        fs::write(room.join("a/b/new"), "x").unwrap();
        until(&watcher, |number, name| {
            number == b && name == Some("new".as_ref())
        });
        // One that nobody wants any more stays away.
        let away = aside(&room.join("a"));
        watcher.remove(other);
        drop(away);
        let folders = lock(&watcher.0.folders);
        let left = |number: i32| {
            let mut open = folders.open.values();
            open.any(|it| it.number == number && it.open.is_some() && !it.is_leaving)
        };
        assert!(left(b) && !left(other) && folders.aside.is_empty());
        drop(folders);
        // It is told that the one it watched is gone.
        crate::files::rename_new(&room.join("a"), &room.join("c")).unwrap();
        until(&watcher, |number, name| number == b && name.is_none());
        fs::remove_dir_all(room).unwrap();
    }
}
