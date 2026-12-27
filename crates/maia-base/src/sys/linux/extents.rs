//! Where a file lies on its disk, which tells whether two files share it.

use std::fs::File;
use std::os::fd::AsRawFd;

/// `FS_IOC_FIEMAP`, `_IOWR('f', 11, struct fiemap)`.
const FIEMAP: libc::Ioctl = 0xC020_660B_u32 as libc::Ioctl;
/// The extent is the file's last one.
const LAST: u32 = 0x1;
/// Its place is not known yet, or it lies in the file system's own records, or is encoded in a way
/// that a place alone does not tell apart: unknown, not yet written, encrypted, unaligned, inline,
/// packed with others.
const VAGUE: u32 = 0x2 | 0x4 | 0x80 | 0x100 | 0x200 | 0x400;
/// Extents asked for at a time.
const TOGETHER: usize = 64;
/// The most extents compared; a file in more pieces is said not to be known.
const MOST: usize = 4096;

/// A piece of a file: where it begins in the file and on the disk, and its length.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Extent {
    logical: u64,
    physical: u64,
    length: u64,
    reserved: [u64; 2],
    flags: u32,
    more_reserved: [u32; 3],
}

#[repr(C)]
#[derive(Debug)]
struct Map {
    start: u64,
    length: u64,
    flags: u32,
    mapped: u32,
    count: u32,
    reserved: u32,
    extents: [Extent; TOGETHER],
}

/// The places of a file on its disk: for each piece its start in the file, its start on the disk
/// and its length. `None` when the file system does not say, or not of every piece.
pub fn of(file: &File) -> Option<Vec<(u64, u64, u64)>> {
    let mut out = Vec::new();
    let mut start = 0;
    while out.len() < MOST {
        let mut map = Map {
            start,
            length: u64::MAX - start,
            flags: 0,
            mapped: 0,
            count: TOGETHER as u32,
            reserved: 0,
            extents: [Extent::default(); TOGETHER],
        };
        // SAFETY: the kernel reads the head of `map` and writes at most `count` extents behind
        // it, which is how many there is room for. Both types are laid out as in its headers,
        // and every bit pattern is a value of their integers.
        let done = unsafe { libc::ioctl(file.as_raw_fd(), FIEMAP, &raw mut map) };
        if done != 0 {
            return None;
        }
        let found = map.extents.get(..map.mapped as usize)?;
        for extent in found {
            if extent.flags & VAGUE != 0 || extent.length == 0 {
                return None;
            }
            out.push((extent.logical, extent.physical, extent.length));
        }
        let Some(last) = found.last() else {
            return Some(out);
        };
        if last.flags & LAST != 0 {
            return Some(out);
        }
        start = last.logical.checked_add(last.length)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_shares_its_places_with_itself_and_its_clones_only() {
        let folder = std::env::temp_dir().join(format!("maia-extents-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let make = |name: &str| {
            let path = folder.join(name);
            std::fs::write(&path, vec![7_u8; 300_000]).unwrap();
            let file = File::open(path).unwrap();
            file.sync_all().unwrap();
            file
        };
        let (a, b) = (make("a"), make("b"));
        let same = File::open(folder.join("a")).unwrap();
        // Some file systems don't say; then there is nothing to compare.
        if let (Some(of_a), Some(of_b)) = (of(&a), of(&b)) {
            assert_ne!(of_a, []);
            assert_ne!(of_a, of_b);
            assert_eq!(Some(&of_a), of(&same).as_ref());
            let length: u64 = of_a.iter().map(|piece| piece.2).sum();
            assert!(length >= 300_000, "every piece is there: {of_a:?}");
            let clone = File::create(folder.join("c")).unwrap();
            if rustix::fs::ioctl_ficlone(&clone, &a).is_ok() {
                clone.sync_all().unwrap();
                assert_eq!(Some(of_a), of(&clone));
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
