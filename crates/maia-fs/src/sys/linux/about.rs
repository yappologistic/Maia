use std::io;

use maia_base::folder::{Folder, Names};
use rustix::fs::{AtFlags, FileType, Statx, StatxFlags, StatxTimestamp, statx};

use crate::listing::About;

/// What is asked of each file, and no more.
const ASKED: StatxFlags = StatxFlags::TYPE
    .union(StatxFlags::MODE)
    .union(StatxFlags::UID)
    .union(StatxFlags::SIZE)
    .union(StatxFlags::MTIME)
    .union(StatxFlags::BTIME)
    .union(StatxFlags::ATIME);

fn time(stamp: StatxTimestamp) -> i64 {
    stamp
        .tv_sec
        .saturating_mul(1_000_000_000)
        .saturating_add(i64::from(stamp.tv_nsec))
}

fn has(about: &Statx, what: StatxFlags) -> bool {
    about.stx_mask & what.bits() != 0
}

/// What the file at `index` of the `names` of `folder` says about itself; a link says what its
/// target does, or what it does itself when that is missing.
pub(crate) fn about(folder: &Folder, names: &Names, index: usize) -> io::Result<About> {
    let name = names.os(index);
    let itself = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    let own = statx(folder, name, itself, ASKED)?;
    let link = FileType::from_raw_mode(own.stx_mode.into()) == FileType::Symlink;
    let about = if link {
        statx(folder, name, AtFlags::NO_AUTOMOUNT, ASKED).unwrap_or(own)
    } else {
        own
    };
    let when = |flag, stamp| has(&about, flag).then(|| time(stamp));
    Ok(About {
        mode: about.stx_mode.into(),
        link,
        hidden: false,
        system: false,
        owner: about.stx_uid,
        size: about.stx_size,
        modified: when(StatxFlags::MTIME, about.stx_mtime),
        created: when(StatxFlags::BTIME, about.stx_btime),
        accessed: when(StatxFlags::ATIME, about.stx_atime),
    })
}
