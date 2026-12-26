//! What the kernel tells of a program that runs.

use std::ffi::OsStr;
use std::mem::{MaybeUninit, size_of};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// A program that runs.
#[derive(Clone, Debug)]
pub struct Program {
    /// When it started, in microseconds since 1970.
    pub start: u64,
    /// Its name.
    pub name: String,
    /// Whose it is.
    pub uid: u32,
}

/// It has ended, and its parent has not asked how.
const ZOMBIE: u32 = 5;

/// The one numbered `pid`, unless it has ended.
pub fn read(pid: u32) -> Option<Program> {
    let pid = i32::try_from(pid).ok()?;
    let mut about = MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: as much is written as is said that there is room for, and numbers may be zero.
    let about = unsafe {
        let room = about.as_mut_ptr().cast();
        if libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, room, size) != size {
            return None;
        }
        about.assume_init()
    };
    if about.pbi_status == ZOMBIE {
        return None;
    }
    let short: Vec<u8> = about.pbi_name.iter().map(|&letter| letter as u8).collect();
    let short = short.split(|&byte| byte == 0).next().unwrap_or_default();
    let name = file_name(pid).unwrap_or_else(|| String::from_utf8_lossy(short).into_owned());
    Some(Program {
        start: about.pbi_start_tvsec * 1_000_000 + about.pbi_start_tvusec,
        name,
        uid: about.pbi_uid,
    })
}

/// The name of the file it runs from: the kernel cuts its own short.
fn file_name(pid: i32) -> Option<String> {
    let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the path is written into `path`, whose length is what is given.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let path = path.get(..usize::try_from(length).ok()?)?;
    let name = Path::new(OsStr::from_bytes(path)).file_name()?;
    Some(name.to_string_lossy().into_owned())
}
