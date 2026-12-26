//! Tags and where a download came from, in streams of the file: more content of it under names of
//! their own, which goes where the file goes. Browsers write one as well.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use maia_base::files::read_start;

use crate::tags::parse;

const TAGS: &str = "maia.tags";
const FROM: &str = "Zone.Identifier";
/// What is longer is not meant for people.
const LONGEST: u64 = 4096;

/// To change the times of a file, and to open a folder.
const WRITE_ATTRIBUTES: u32 = 0x100;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;

fn stream(path: &Path, name: &str) -> PathBuf {
    let mut stream = OsString::from(path);
    stream.push(":");
    stream.push(name);
    stream.into()
}

fn text(path: &Path, name: &str) -> Option<String> {
    // A path that ends in a root has no name that a stream could follow.
    path.file_name()?;
    let text = read_start(&stream(path, name), LONGEST)?;
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// The tags of a file.
pub(crate) fn tags(path: &Path) -> Vec<String> {
    text(path, TAGS)
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// Gives the file exactly these. When it changed stays as it was: its content did not.
pub(crate) fn set_tags(path: &Path, tags: &[String]) -> io::Result<()> {
    let cannot = || io::Error::other("This drive can't keep tags");
    path.file_name().ok_or_else(cannot)?;
    // Held open, so that the stream is not taken for a new file should this one go meanwhile.
    let file = OpenOptions::new()
        .access_mode(WRITE_ATTRIBUTES)
        .custom_flags(BACKUP_SEMANTICS)
        .open(path)?;
    let modified = fs::metadata(path)?.modified()?;
    if tags.is_empty() && text(path, TAGS).is_none() {
        return Ok(());
    }
    // Without tags it is left with nothing in it. Deleting is what is done to files.
    let written = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(stream(path, TAGS))
        .and_then(|mut stream| stream.write_all(tags.join(",").as_bytes()));
    written.map_err(|error| match error.kind() {
        io::ErrorKind::InvalidFilename | io::ErrorKind::NotFound => cannot(),
        _ => error,
    })?;
    file.set_modified(modified)
}

/// The address a file was fetched from, and the page that linked to it.
pub(crate) fn origin(path: &Path) -> [Option<String>; 2] {
    let text = text(path, FROM).unwrap_or_default();
    ["HostUrl=", "ReferrerUrl="].map(|name| {
        let mut lines = text.lines().map(str::trim);
        let address = lines.find_map(|line| line.strip_prefix(name))?;
        (!address.is_empty()).then(|| address.to_owned())
    })
}
