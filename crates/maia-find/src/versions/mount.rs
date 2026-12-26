use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

/// A mount as the kernel's table tells it, with the part of the file system that shows there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    /// Where it is mounted.
    pub(super) point: PathBuf,
    /// The path in its file system that is seen there: the subvolume, for btrfs.
    pub(super) root: PathBuf,
    /// The numbers of the device, the same for each mount of one file system.
    pub(super) device: Vec<u8>,
    /// The kind of file system.
    pub(super) kind: Vec<u8>,
}

impl Mount {
    /// The table of this machine.
    pub const TABLE: &'static str = "/proc/self/mountinfo";
    /// A table is read this far; a line has some hundred bytes.
    pub const LONGEST: u64 = 8 << 20;

    /// Reads a table written as [`TABLE`](Self::TABLE) is.
    pub fn table(text: &[u8]) -> Vec<Self> {
        let mount = |line: &[u8]| {
            // A few fields that may be missing end with a dash.
            let dash = memchr::memmem::find(line, b" - ")?;
            let (fields, rest) = line.split_at_checked(dash)?;
            let mut fields = fields.split(|&byte| byte == b' ').skip(2);
            let kind = rest.get(3..)?.split(|&byte| byte == b' ').next()?;
            Some(Self {
                device: fields.next()?.to_vec(),
                root: unescape(fields.next()?),
                point: unescape(fields.next()?),
                kind: kind.to_vec(),
            })
        };
        text.split(|&byte| byte == b'\n')
            .filter_map(mount)
            .collect()
    }

    /// Whether it is a kind of disk that backups are made to. A share may be dead, and would hold
    /// up the search.
    pub(super) fn is_disk(&self) -> bool {
        const DISKS: [&[u8]; 14] = [
            b"ext2",
            b"ext3",
            b"ext4",
            b"btrfs",
            b"xfs",
            b"f2fs",
            b"vfat",
            b"exfat",
            b"ntfs",
            b"ntfs3",
            b"fuseblk",
            b"bcachefs",
            b"zfs",
            b"jfs",
        ];
        DISKS.contains(&&*self.kind)
    }
}

/// Blanks and backslashes are written as three octal digits.
fn unescape(text: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let digits = after.first_chunk::<3>().filter(|_| byte == b'\\');
        let value = digits
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if value.is_some() {
            rest = after.get(3..).unwrap_or_default();
        }
        out.push(value.unwrap_or(byte));
    }
    OsString::from_vec(out).into()
}
