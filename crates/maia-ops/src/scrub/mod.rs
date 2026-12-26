//! Photos as they may be shared: without where they were taken, and without the camera that took
//! them and whose it is. The original is never touched; a cleaned copy is made.
//!
//! JPEG, PNG, WebP and TIFF are cleaned here, in place: the fields are blanked, so that nothing
//! moves and the picture itself is neither decoded nor written anew. What else such a file has
//! the same in goes too: XMP and IPTC records, text that repeats the Exif, pictures and videos
//! hung on at the end. Other kinds go through `exiftool`, and can't be cleaned without it.

mod fields;
mod formats;
#[cfg(test)]
mod tests;

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use maia_base::Sockets;
use maia_base::files::open_plain;
use maia_base::names::extension_at;
use maia_base::say;
use maia_base::tool::{NOWHERE, Tools};
use maia_base::work::Cancel;

use crate::job::name_of;
use crate::job::outcome::worded;

/// The largest picture that is cleaned, as it is held in memory for that.
const MOST: u64 = 512 << 20;
/// The longest that `exiftool` may take for one.
const PATIENCE: Duration = Duration::from_secs(60);

/// The extension of a path in small letters.
fn ending(path: &Path) -> Vec<u8> {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let ending = name.get(extension_at(name)..).unwrap_or_default();
    ending.to_ascii_lowercase()
}

/// Whether a file of this name is a picture that is cleaned here.
fn is_own(path: &Path) -> bool {
    matches!(
        &*ending(path),
        b"jpg" | b"jpeg" | b"jpe" | b"png" | b"webp" | b"tif" | b"tiff"
    )
}

/// Whether a file of this name is a picture that `exiftool` cleans.
fn is_other(path: &Path) -> bool {
    matches!(
        &*ending(path),
        b"heic"
            | b"heif"
            | b"avif"
            | b"dng"
            | b"cr2"
            | b"cr3"
            | b"nef"
            | b"arw"
            | b"orf"
            | b"rw2"
            | b"raf"
    )
}

/// Whether a file of this name is a picture that can say where it was taken.
pub fn applies(path: &Path) -> bool {
    is_own(path) || is_other(path)
}

/// Whether such a picture can be cleaned with the programs there are.
pub fn possible(path: &Path, tools: &Tools) -> bool {
    is_own(path) || is_other(path) && tools.have("exiftool")
}

/// The picture at `path` without its place and its camera.
///
/// # Errors
///
/// When it can't be read, or is not of a kind that can be cleaned: never a picture that may
/// still say it.
pub fn clean(path: &Path, tools: &Tools, cancel: &Cancel) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = open_plain(path).ok_or_else(|| io::Error::other("it can't be read"))?;
    file.take(MOST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST {
        return Err(io::Error::other(format!(
            "it is larger than {}",
            say::size(MOST)
        )));
    }
    // By what it is, and not by its name: phones send HEIC pictures that are called ".jpg".
    if !is_other(path) && formats::clean(&mut bytes) {
        return Ok(bytes);
    }
    drop(bytes);
    with_exiftool(path, tools, cancel)
}

fn with_exiftool(path: &Path, tools: &Tools, cancel: &Cancel) -> io::Result<Vec<u8>> {
    let tool = tools
        .tool("exiftool")
        .map_err(|_| io::Error::other("that needs exiftool"))?;
    let gone = [
        "-gps:all=",
        "-xmp:all=",
        "-iptc:all=",
        "-makernotes:all=",
        "-Make=",
        "-Model=",
        "-HostComputer=",
        "-Artist=",
        "-LensMake=",
        "-LensModel=",
        "-SerialNumber=",
        "-InternalSerialNumber=",
        "-BodySerialNumber=",
        "-LensSerialNumber=",
        "-CameraOwnerName=",
        "-OwnerName=",
    ];
    let tool = tool.args(["-q", "-q", "-o", "-"]).args(gone);
    let tool = tool.arg(std::path::absolute(path)?).cancel(cancel);
    let tool = tool.confined(NOWHERE, Sockets::None);
    let answer = tool.timeout(PATIENCE).most_output(MOST as usize).run()?;
    if !answer.ok() || answer.out.is_empty() {
        return Err(io::Error::other("exiftool couldn't read it"));
    }
    Ok(answer.out)
}

/// How long copies stay when nobody takes them away. The mail program reads them when it sends,
/// which may be hours after; the folder they are in may be in memory.
const KEPT: Duration = Duration::from_hours(24);
/// The folders of copies are called this and a number.
const FOLDER: &str = "maia-shared-";

/// What to attach for `files`: copies without place and camera of the pictures among them, in a
/// new folder in `runtime` that only this user can open, and the rest as they are. Two pictures
/// of one name both keep it.
///
/// # Errors
///
/// "Couldn't leave out the place in photo.heic: that needs exiftool". Nothing is left then.
pub fn copies(
    files: &[PathBuf],
    runtime: &Path,
    tools: &Tools,
    cancel: &Cancel,
) -> io::Result<Vec<PathBuf>> {
    clear_old(runtime);
    let mut folder = None;
    let copies = files.iter().map(|file| {
        if !applies(file) {
            return Ok(file.clone());
        }
        let cleaned = clean(file, tools, cancel).map_err(|error| {
            let why = say::error(&error);
            worded(
                &error,
                format!("Couldn't leave out the place in {}: {why}", name_of(file)),
            )
        })?;
        let folder = match &mut folder {
            Some(folder) => folder,
            None => folder.insert(new_folder(runtime)?),
        };
        write(folder, file, &cleaned)
    });
    let copies: io::Result<Vec<PathBuf>> = copies.collect();
    if copies.is_err()
        && let Some(folder) = folder
    {
        let _ = fs::remove_dir_all(folder);
    }
    copies
}

fn new_folder(runtime: &Path) -> io::Result<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = runtime.join(format!("{FOLDER}{}-{next}", std::process::id()));
        // Never one that is there: it may be somebody else's trap.
        match fs::DirBuilder::new().mode(0o700).create(&folder) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| folder),
        }
    }
}

fn write(folder: &Path, file: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let name = file.file_name().unwrap_or_default();
    let mut to = folder.join(name);
    let mut next = 0;
    loop {
        let new = fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&to);
        match new {
            Ok(mut new) => return new.write_all(bytes).map(|()| to),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                next += 1;
                // A slash can be in no name, so this folder is no picture's.
                let apart = folder.join(format!("{next}.other"));
                match fs::create_dir(&apart) {
                    Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                        return Err(error);
                    }
                    _ => to = apart.join(name),
                }
            }
            Err(error) => return Err(error),
        }
    }
}

/// Takes away our copies of days ago.
fn clear_old(runtime: &Path) {
    let us = rustix::process::getuid().as_raw();
    for entry in fs::read_dir(runtime).into_iter().flatten().flatten() {
        let ours = entry
            .file_name()
            .as_encoded_bytes()
            .starts_with(FOLDER.as_bytes());
        let Some(about) = ours.then(|| entry.metadata().ok()).flatten() else {
            continue;
        };
        let age = about.modified().ok();
        let age = age.and_then(|made| SystemTime::now().duration_since(made).ok());
        if about.is_dir() && about.uid() == us && age.is_some_and(|age| age > KEPT) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}
