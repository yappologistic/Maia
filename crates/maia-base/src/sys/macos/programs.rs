//! What the kernel tells of a program that runs.

use std::ffi::OsStr;
use std::mem::{MaybeUninit, size_of, size_of_val};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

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
    Some(file(pid)?.file_name()?.to_string_lossy().into_owned())
}

/// The file it runs from, where that is now.
fn file(pid: i32) -> Option<PathBuf> {
    let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the path is written into `path`, whose length is what is given.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let path = path.get(..usize::try_from(length).ok()?)?;
    (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(path)))
}

/// The numbers of the programs of this person that run from the file at `path`, without this one.
pub fn of_file(path: &Path) -> Vec<u32> {
    // SAFETY: without room for an answer only how many there are is said.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    // Some may start meanwhile.
    let mut all = vec![0_i32; usize::try_from(count).unwrap_or(0) + 64];
    let size = i32::try_from(size_of_val(&*all)).unwrap_or(0);
    // SAFETY: as much is written as is said that there is room for.
    let count = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast(), size) };
    all.truncate(usize::try_from(count).unwrap_or(0));
    let person = rustix::process::getuid().as_raw();
    all.retain(|&pid| file(pid).is_some_and(|file| file == path));
    let numbers = all.into_iter().filter_map(|pid| u32::try_from(pid).ok());
    numbers
        .filter(|&pid| pid != std::process::id())
        .filter(|&pid| read(pid).is_some_and(|program| program.uid == person))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;
    use crate::tool::Tool;

    #[test]
    fn who_runs_from_a_file_is_found_and_this_one_is_not() {
        let own = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
        assert!(!of_file(&own).contains(&std::process::id()));
        let sleep = Path::new("/bin/sleep");
        let other = Tool::program(sleep).unwrap().arg("60");
        let nothing = Stdio::null;
        let mut other = other.start(nothing(), nothing(), nothing()).unwrap();
        let number = other.child.id();
        assert!(of_file(sleep).contains(&number));
        other.end();
        assert!(!of_file(sleep).contains(&number));
    }
}
