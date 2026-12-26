//! Being told what is done in folders. Each has a request open with the system, which answers all
//! of them in one place.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    ReadDirectoryChangesW,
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
/// The key of the message that ends the waiting. Folders are numbered from 0 on.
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
    open: File,
    /// From [`Box::into_raw`].
    loan: *mut Loan,
    /// Nobody wants to know of it any more, and it goes with the answer.
    is_leaving: bool,
}

// SAFETY: the loan belongs to the folder alone, and whoever has the lock around the folders.
unsafe impl Send for Folder {}

/// Has the system tell what is done in folders.
pub struct Watcher {
    port: OwnedHandle,
    folders: Mutex<Folders>,
}

#[derive(Default)]
struct Folders {
    open: HashMap<i32, Folder>,
    next: i32,
}

impl fmt::Debug for Watcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Watcher").field(&self.port).finish()
    }
}

impl Watcher {
    /// Watches nothing yet.
    pub fn new() -> io::Result<Self> {
        // SAFETY: this makes a new port, which is nobody else's.
        let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, None, 0, 1) }
            .map_err(|error| wide::error(&error))?;
        Ok(Self {
            // SAFETY: as above.
            port: unsafe { OwnedHandle::from_raw_handle(port.0) },
            folders: Mutex::default(),
        })
    }

    fn port(&self) -> HANDLE {
        HANDLE(self.port.as_raw_handle())
    }

    /// Watches the folder at `path` too, and gives its number. Something may be told of it before
    /// this answers. A disk that does not answer keeps whoever asks.
    pub fn add(&self, path: &Path) -> io::Result<i32> {
        // It shares everything, so it is in nobody's way who renames or deletes the folder.
        let open = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY.0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).0)
            .open(path)?;
        let mut folders = lock(&self.folders);
        let number = folders.next;
        folders.next += 1;
        // SAFETY: both are open, and the answers carry the number.
        unsafe {
            CreateIoCompletionPort(
                HANDLE(open.as_raw_handle()),
                Some(self.port()),
                number as usize,
                0,
            )
        }
        .map_err(|error| wide::error(&error))?;
        let loan = Box::new(Loan {
            overlapped: OVERLAPPED::default(),
            names: [0; ROOM],
        });
        let folder = Folder {
            open,
            loan: Box::into_raw(loan),
            is_leaving: false,
        };
        // A file is refused here.
        if let Err(error) = folder.ask() {
            folder.close();
            return Err(error);
        }
        folders.open.insert(number, folder);
        Ok(number)
    }

    /// Lets go of the folder of this number.
    pub fn remove(&self, number: i32) {
        if let Some(folder) = lock(&self.folders).open.get_mut(&number) {
            folder.leave();
        }
    }

    /// Waits until something is told, [`end`](Self::end) is called or `longest` has passed. An
    /// error means that nothing will be told any more.
    pub fn wait(
        &self,
        longest: Option<Duration>,
        tell: &mut dyn FnMut(Told<'_>),
    ) -> io::Result<()> {
        let Some((number, length)) = self.answer(longest)? else {
            return Ok(());
        };
        let mut names = Vec::new();
        {
            let mut folders = lock(&self.folders);
            let Some(folder) = take(&mut folders, number) else {
                return Ok(());
            };
            if let Some(length) = length {
                folder.told(length, &mut names);
            }
            // One that failed is not asked again, or a share that went away would fail for ever.
            if length.is_some() && folder.ask().is_ok() {
                folders.open.insert(number, folder);
            } else {
                // It is gone, or its disk is.
                names.clear();
                folder.close();
            }
        }
        if names.is_empty() {
            tell(Told::In(number, None));
        }
        for name in &names {
            tell(Told::In(number, Some(name)));
        }
        Ok(())
    }

    /// The next answer: of which folder, and how many bytes of names it has, unless it failed.
    fn answer(&self, longest: Option<Duration>) -> io::Result<Option<(i32, Option<usize>)>> {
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
        let number = i32::try_from(key).ok();
        Ok(number.map(|number| (number, length)))
    }

    /// Has whoever waits stop waiting.
    pub fn end(&self) {
        // SAFETY: the port is open, and the message carries no address.
        let _ = unsafe { PostQueuedCompletionStatus(self.port(), 0, END, None) };
    }

    /// Whether nothing was told that nobody has taken yet, as far as the system says.
    pub fn is_quiet(&self) -> bool {
        true
    }
}

/// Takes the folder that has answered out, unless it was only waiting to go.
fn take(folders: &mut MutexGuard<'_, Folders>, number: i32) -> Option<Folder> {
    let folder = folders.open.remove(&number)?;
    if folder.is_leaving {
        folder.close();
        return None;
    }
    Some(folder)
}

impl Folder {
    /// Asks what is done in it from now on. What was done since the last answer is told as well.
    fn ask(&self) -> io::Result<()> {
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
                HANDLE(self.open.as_raw_handle()),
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

    /// Adds the names of an answer that has `length` bytes of them. None are there when there
    /// were too many, or when it failed.
    fn told(&self, length: usize, names: &mut Vec<OsString>) {
        // SAFETY: the request was answered, so the loan is ours until the next one.
        let words = unsafe { &(*self.loan).names };
        let bytes: Vec<u8> = words
            .iter()
            .take(length.div_ceil(4))
            .flat_map(|word| word.to_ne_bytes())
            .collect();
        names.extend(Names(Some(&bytes)));
    }

    /// Calls the open request off. The answer to that is still to come.
    fn leave(&mut self) {
        if !std::mem::replace(&mut self.is_leaving, true) {
            // SAFETY: the folder is open, and the request, if it was not answered already, has
            // this address.
            let _ = unsafe {
                CancelIoEx(
                    HANDLE(self.open.as_raw_handle()),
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

impl Drop for Watcher {
    fn drop(&mut self) {
        for folder in lock(&self.folders).open.values_mut() {
            folder.leave();
        }
        let begun = Instant::now();
        while !lock(&self.folders).open.is_empty() && begun.elapsed() < PATIENCE {
            if let Ok(Some((number, _))) = self.answer(Some(PATIENCE)) {
                take(&mut lock(&self.folders), number);
            }
        }
        // What the system did not give back is never freed: it may still write there.
    }
}

/// The names in an answer: the way to the next, what was done, the length and the name.
struct Names<'a>(Option<&'a [u8]>);

impl Iterator for Names<'_> {
    type Item = OsString;

    fn next(&mut self) -> Option<OsString> {
        let entry = self.0.take()?;
        let number = |at: usize| {
            let bytes = entry.get(at..at + 4)?.try_into().ok()?;
            usize::try_from(u32::from_le_bytes(bytes)).ok()
        };
        let (next, length) = (number(0)?, number(8)?);
        let name = entry.get(12..12 + length)?;
        if next > 0 {
            self.0 = entry.get(next..);
        }
        let letters = name.as_chunks().0.iter().copied().map(u16::from_le_bytes);
        Some(OsString::from_wide(&letters.collect::<Vec<_>>()))
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(names, ["ab", "\u{e9}"]);
        bytes.truncate(27);
        assert_eq!(Names(Some(&bytes)).count(), 1);
        assert_eq!(Names(Some(&[])).count(), 0);
        assert_eq!(Names(Some(&entry(4000, "a"))).count(), 1);
    }
}
