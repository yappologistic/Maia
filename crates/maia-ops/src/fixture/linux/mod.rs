//! Disks for tests, in memory.

mod caseless;

use maia_testkit::{MOUNTING, found};
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};

use rustix::fs::statvfs;
use rustix::io::Errno;
use rustix::mount::{MountFlags, UnmountFlags, mount, unmount};

use super::until;

/// A folder on another disk than the one for temporary files, called `name`.
pub(super) fn elsewhere(name: &str) -> Option<PathBuf> {
    let far = Path::new("/dev/shm").join(name);
    fs::create_dir(&far).is_ok().then_some(far)
}

/// A disk that is mounted at a folder until this goes.
pub(crate) struct Disk(PathBuf);

impl Disk {
    /// One of so many kilobytes. `None` where this may not be mounted.
    pub(crate) fn small(at: &Path, size: u32) -> Option<Self> {
        let size = CString::new(format!("size={size}k")).unwrap();
        let made = mount("tmpfs", at, "tmpfs", MountFlags::empty(), Some(&*size));
        found(MOUNTING, made.ok())?;
        Some(Self(at.to_owned()))
    }

    /// One whose clock goes in steps of some milliseconds, as that of most disks does. `None` where
    /// this may not be mounted.
    pub(super) fn slow_clock(at: &Path) -> Option<Self> {
        let made = mount("ramfs", at, "ramfs", MountFlags::empty(), None);
        found(MOUNTING, made.ok())?;
        Some(Self(at.to_owned()))
    }

    /// What is in `from` shown a second time.
    pub(crate) fn again(from: &Path, at: &Path) -> Option<Self> {
        found(MOUNTING, mount(from, at, "", MountFlags::BIND, None).ok())?;
        Some(Self(at.to_owned()))
    }

    /// One that takes "a" and "A" for one name. `None`, said, where that cannot be mounted.
    pub(super) fn caseless(at: &Path) -> Option<Self> {
        found(MOUNTING, caseless::mount_at(at))?;
        Some(Self(at.to_owned()))
    }

    /// How many blocks are free.
    pub(crate) fn free(&self) -> u64 {
        statvfs(&self.0).unwrap().f_bavail
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        // A program that another test starts at this moment holds what is open here until it runs,
        // so a disk in use is asked again.
        until("the disk to be free", || {
            match unmount(&self.0, UnmountFlags::empty()) {
                Err(Errno::BUSY) => false,
                Err(_) if std::thread::panicking() => true,
                done => {
                    done.unwrap();
                    true
                }
            }
        });
    }
}
