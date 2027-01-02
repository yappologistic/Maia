use std::ffi::{CStr, OsStr, c_char};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) use super::super::unix::mounts::space;
pub(crate) use super::desktop::clearable;
use crate::mounts::Mount;
use crate::tool::Tool;

/// Everything that is mounted, as the system remembers it: it does not wait for a disk that is
/// slow to answer.
pub(crate) fn all() -> Vec<Mount> {
    let mut room: Vec<libc::statfs> = Vec::with_capacity(256);
    let bytes = libc::c_int::try_from(room.capacity() * size_of::<libc::statfs>()).unwrap_or(0);
    // SAFETY: at most `bytes` are written behind the pointer, which is the room there is.
    let found = unsafe { libc::getfsstat(room.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    let found = usize::try_from(found).unwrap_or(0).min(room.capacity());
    // SAFETY: the system says that it filled in this many, no more than there was room for.
    unsafe { room.set_len(found) };
    room.iter().map(mount).collect()
}

fn mount(disk: &libc::statfs) -> Mount {
    let has = |flag: libc::c_int| disk.f_flags & flag.cast_unsigned() != 0;
    let path = PathBuf::from(OsStr::from_bytes(text(&disk.f_mntonname)));
    // The person's own disks are in this folder, under what they are called.
    let label = path
        .strip_prefix("/Volumes")
        .ok()
        .map(Path::to_string_lossy);
    let device = String::from_utf8_lossy(text(&disk.f_mntfromname)).into_owned();
    Mount {
        kind: String::from_utf8_lossy(text(&disk.f_fstypename)).into_owned(),
        label: label.map(String::from).unwrap_or_default(),
        is_whole: true,
        // The system marks the parts of itself that are not meant to be looked at.
        is_drive: path == Path::new("/") || !has(libc::MNT_DONTBROWSE),
        is_disk: has(libc::MNT_LOCAL),
        is_remote: !has(libc::MNT_LOCAL),
        number: device.clone(),
        root: PathBuf::from("/"),
        device,
        path,
    }
}

fn text(field: &[c_char]) -> &[u8] {
    // SAFETY: the system ends each of its texts with a nul within the field.
    unsafe { CStr::from_ptr(field.as_ptr()) }.to_bytes()
}

/// The list says what each is.
pub(crate) fn look(_: &mut Mount) {}

/// Asks the system's own program for disks, which says `Solid State: No` of one that turns.
pub(crate) fn turns(mount: &Mount) -> bool {
    let answer = Tool::program(Path::new("/usr/sbin/diskutil")).and_then(|tool| {
        tool.args(["info", &mount.device])
            .timeout(Duration::from_secs(10))
            .run()
    });
    answer.is_ok_and(|answer| {
        let text = String::from_utf8_lossy(&answer.out);
        let solid = text
            .lines()
            .filter_map(|line| line.split_once("Solid State:"));
        solid.into_iter().any(|(_, says)| says.trim() == "No")
    })
}
