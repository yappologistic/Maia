//! Puts files from several places together in a stage, under the names they get in an archive.
//! They are laid out as further names of the same files, which takes no room and no time; what
//! cannot have one is copied. Programs only read them there.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::copy::{Failure, Piece, Purpose};
use crate::job::Work;
use crate::job::outcome::Note;
use crate::measure::size_of;
use crate::place::{Place, is_spelled_otherwise};
use crate::remove;

/// Lays `source` out at `to`, which is in a stage. Something there is replaced, but a folder is
/// merged into by a folder.
pub(super) fn lay(work: &Work<'_>, source: &Path, to: &Path) -> Result<(), Failure> {
    let fail = |error| Failure::at(source, error);
    let about = fs::symlink_metadata(source).map_err(fail)?;
    let there = fs::symlink_metadata(to).ok();
    let merge = there
        .as_ref()
        .is_some_and(|there| there.is_dir() && about.is_dir());
    if there.is_some() && is_spelled_otherwise(to) {
        return Err(fail(alike(to)));
    }
    if there.is_some() && !merge {
        Place::new(to)
            .and_then(|to| remove::ours(&to))
            .map_err(fail)?;
    }
    if about.is_symlink() {
        let target = fs::read_link(source).map_err(fail)?;
        return std::os::unix::fs::symlink(target, to).map_err(fail);
    }
    if about.is_dir() {
        return folder(work, source, to, &about, merge);
    }
    if !about.is_file() {
        // Pipes and devices are nothing to an archive.
        work.state.remark(source, Note::LeftOut);
        return Ok(());
    }
    work.state.check().map_err(fail)?;
    if fs::hard_link(source, to).is_ok() {
        return Ok(());
    }
    // On another disk, or someone else's file.
    work.expect_more(size_of(&[source.to_path_buf()], work.state.cancel_signal()));
    let piece = Piece {
        from: Place::new(source).map_err(fail)?,
        what: None,
        to: Place::new(to).map_err(fail)?,
        merge: false,
    };
    let copier = work.copier(Purpose::Copy, [source, to].into_iter());
    copier.copy(&piece).map(drop)
}

/// For a disk that cannot hold what goes into an archive, or was in it.
pub(super) fn alike(path: &Path) -> io::Error {
    let name = crate::job::name_of(path);
    io::Error::other(format!(
        "its disk takes “{name}” and another name in the archive for the same"
    ))
}

fn folder(
    work: &Work<'_>,
    source: &Path,
    to: &Path,
    about: &fs::Metadata,
    merge: bool,
) -> Result<(), Failure> {
    let fail = |error| Failure::at(source, error);
    if !merge {
        fs::create_dir(to).map_err(fail)?;
    }
    for entry in fs::read_dir(source).map_err(fail)? {
        let name = entry.map_err(fail)?.file_name();
        // The stage itself is in it when an archive is made in the folder it is made from.
        if is_part(&name) {
            continue;
        }
        lay(work, &source.join(&name), &to.join(&name))?;
    }
    // Last: a folder that may not be written to could not be filled.
    let mode = about.permissions().mode() & 0o7777;
    let _ = fs::set_permissions(to, fs::Permissions::from_mode(mode));
    if let (Ok(modified), Ok(folder)) = (about.modified(), fs::File::open(to)) {
        let _ = folder.set_modified(modified);
    }
    Ok(())
}

/// Whether it is the hidden name of what a job is still making: ours, or another one's.
fn is_part(name: &std::ffi::OsStr) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let name = name.as_bytes();
    name.starts_with(b".") && name.ends_with(crate::place::PART.as_bytes())
}

/// Notes what at or below `paths` a program leaves out that packs them from where they are, or
/// packs as an empty file. A `tar` has pipes and devices, though no sockets; others have none.
pub(super) fn note_left_out(work: &Work<'_>, paths: &[PathBuf], tar: bool) {
    let note = |path: &Path, kind: fs::FileType| {
        let is_kept = kind.is_dir() || kind.is_file() || kind.is_symlink();
        if !is_kept && (!tar || kind.is_socket()) {
            work.state.remark(path, Note::LeftOut);
        }
        kind.is_dir()
    };
    let kind = |path: &PathBuf| fs::symlink_metadata(path).map(|about| about.file_type());
    let folders = paths
        .iter()
        .filter(|path| kind(path).is_ok_and(|kind| note(path, kind)));
    let mut folders: Vec<PathBuf> = folders.cloned().collect();
    while let Some(folder) = folders.pop() {
        if work.state.cancelled() {
            return;
        }
        // What cannot be read the program complains about.
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| note(&path, kind)) {
                folders.push(path);
            }
        }
    }
}

/// The names of what is directly in `folder`, sorted.
pub(super) fn names_in(folder: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    let entries = fs::read_dir(folder)?;
    let names = entries.map(|entry| Ok(entry?.file_name()));
    let mut names = names.collect::<io::Result<Vec<_>>>()?;
    names.sort_unstable();
    Ok(names)
}

/// The size of files, which is what reading them counts for.
pub(super) fn bytes_of(work: &Work<'_>, paths: &[PathBuf]) -> u64 {
    size_of(paths, work.state.cancel_signal()).bytes
}
