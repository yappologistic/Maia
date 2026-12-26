use std::ffi::{CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// Where something is mounted.
pub(crate) fn points() -> Vec<PathBuf> {
    let count = |room: &mut Vec<libc::statfs>| {
        let bytes = libc::c_int::try_from(room.capacity() * size_of::<libc::statfs>()).unwrap_or(0);
        // SAFETY: at most `bytes` are written behind the pointer, which is the room there is.
        // It does not wait for a disk that is slow to answer.
        unsafe { libc::getfsstat(room.as_mut_ptr(), bytes, libc::MNT_NOWAIT) }
    };
    let mut room = Vec::with_capacity(256);
    let found = usize::try_from(count(&mut room)).unwrap_or(0);
    // SAFETY: the system says that it filled in this many, no more than there was room for.
    unsafe { room.set_len(found.min(room.capacity())) };
    let point = |disk: &libc::statfs| {
        // SAFETY: the system ends the name with a nul within its field.
        let name = unsafe { CStr::from_ptr(disk.f_mntonname.as_ptr()) };
        PathBuf::from(OsStr::from_bytes(name.to_bytes()))
    };
    room.iter().map(point).collect()
}
