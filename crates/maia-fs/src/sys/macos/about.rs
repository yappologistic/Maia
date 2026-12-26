use std::io;

use maia_base::folder::{Folder, Names};
use rustix::fs::{AtFlags, FileType, statat};

use crate::listing::About;

/// `UF_HIDDEN`, as the library folder in a home has it.
const HIDDEN: u32 = 0x8000;

/// What the file at `index` of the `names` of `folder` says about itself; a link says what its
/// target does, or what it does itself when that is missing.
pub(crate) fn about(folder: &Folder, names: &Names, index: usize) -> io::Result<About> {
    let name = names.os(index);
    let own = statat(folder, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let link = FileType::from_raw_mode(own.st_mode) == FileType::Symlink;
    let about = if link {
        statat(folder, name, AtFlags::empty()).unwrap_or(own)
    } else {
        own
    };
    let when = |seconds: i64, more: i64| {
        let time = seconds.saturating_mul(1_000_000_000).saturating_add(more);
        Some(time)
    };
    Ok(About {
        mode: about.st_mode.into(),
        link,
        hidden: own.st_flags & HIDDEN != 0,
        system: false,
        owner: about.st_uid,
        size: u64::try_from(about.st_size).unwrap_or(0),
        modified: when(about.st_mtime, about.st_mtime_nsec),
        created: when(about.st_birthtime, about.st_birthtime_nsec),
        accessed: when(about.st_atime, about.st_atime_nsec),
    })
}
