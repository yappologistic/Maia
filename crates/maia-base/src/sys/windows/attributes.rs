//! What a disk keeps of a file besides its bytes, name, dates and rights: other streams of bytes,
//! such as where it was downloaded from, a few marks, and when it was made.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM,
    FILE_BASIC_INFO, FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES, FileBasicInfo, FindClose,
    FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard, WIN32_FIND_STREAM_DATA,
};

use super::folder::{ask, itself, real, tell};
use super::wide;
use crate::files::Attributes;

/// Those that say something of the file and not of how the disk stores it.
const KEPT: u32 = FILE_ATTRIBUTE_ARCHIVE.0
    | FILE_ATTRIBUTE_HIDDEN.0
    | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED.0
    | FILE_ATTRIBUTE_READONLY.0
    | FILE_ATTRIBUTE_SYSTEM.0;

/// Copies them. Those the other disk cannot keep are left behind.
pub(crate) fn copy(from: &File, to: &File, which: Attributes) {
    let (Ok(source), Ok(target)) = (real(from), real(to)) else {
        return;
    };
    for stream in streams(&source) {
        let _ = copy_stream(&source, &target, &stream);
    }
    // Last, as one that is read only takes no streams.
    let _ = mark(from, &target, which == Attributes::All);
}

/// Gives what is at `to` the marks of `from` and, `moved`, the moment it was made: a copy is made
/// now.
pub(super) fn mark(from: &File, to: &Path, moved: bool) -> io::Result<()> {
    let to = itself(to, FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0)?;
    let theirs: FILE_BASIC_INFO = ask(from, FileBasicInfo)?;
    let own: FILE_BASIC_INFO = ask(&to, FileBasicInfo)?;
    let marks = own.FileAttributes & !KEPT | theirs.FileAttributes & KEPT;
    let new = FILE_BASIC_INFO {
        // Nothing at all would mean that they stay as they are, and so it does of a date.
        FileAttributes: if marks == 0 {
            FILE_ATTRIBUTE_NORMAL.0
        } else {
            marks
        },
        CreationTime: if moved { theirs.CreationTime } else { 0 },
        ..FILE_BASIC_INFO::default()
    };
    tell(&to, FileBasicInfo, &new)
}

/// The other streams of the file at `path`, each as ":name:$DATA".
fn streams(path: &Path) -> Vec<OsString> {
    let mut found = Vec::new();
    let Ok(path) = wide::path(path) else {
        return found;
    };
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let at = (&raw mut data).cast();
    // SAFETY: the path lives through the call, which writes to `data` alone, of the kind that is
    // asked for.
    let search =
        unsafe { FindFirstStreamW(wide::pointer(&path), FindStreamInfoStandard, at, None) };
    let Ok(search) = search else { return found };
    loop {
        let end = data.cStreamName.iter().position(|&unit| unit == 0);
        let name = data.cStreamName.get(..end.unwrap_or(0)).unwrap_or_default();
        let name = OsString::from_wide(name);
        // The bytes of the file itself.
        if name != "::$DATA" {
            found.push(name);
        }
        // SAFETY: as above; the search is open until it is closed below.
        if unsafe { FindNextStreamW(search, (&raw mut data).cast()) }.is_err() {
            break;
        }
    }
    // SAFETY: it was opened above and is used no more.
    let _ = unsafe { FindClose(search) };
    found
}

fn copy_stream(from: &Path, to: &Path, stream: &OsString) -> io::Result<()> {
    let at = |path: &Path| {
        let mut path = path.as_os_str().to_owned();
        path.push(stream);
        PathBuf::from(path)
    };
    let mut from = File::open(at(from))?;
    let mut options = OpenOptions::new();
    let mut to = options
        .write(true)
        .create(true)
        .truncate(true)
        .open(at(to))?;
    io::copy(&mut from, &mut to).map(drop)
}
