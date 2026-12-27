//! Tags as KDE's file managers write them, and what browsers write on a download.

use std::io;
use std::path::Path;

use rustix::io::Errno;

use super::super::attribute;
use crate::tags::parse;

const TAGS: &str = "user.xdg.tags";

/// What is said when a file has no such attribute.
pub(crate) const NONE: Errno = Errno::NODATA;

fn text(path: &Path, name: &str) -> io::Result<String> {
    let text = attribute::read(path, name)?;
    let text = String::from_utf8_lossy(&text);
    Ok(text.trim_end_matches('\0').trim().to_owned())
}

/// The tags of a file. An error when it has some that cannot be read.
pub(crate) fn tags(path: &Path) -> io::Result<Vec<String>> {
    Ok(parse(&text(path, TAGS)?))
}

/// Gives the file exactly these.
pub(crate) fn set_tags(path: &Path, tags: &[String]) -> io::Result<()> {
    let text = (!tags.is_empty()).then(|| tags.join(","));
    attribute::write(path, TAGS, text.as_deref().map(str::as_bytes))
}

/// The address a file was fetched from, and the page that linked to it.
pub(crate) fn origin(path: &Path) -> [Option<String>; 2] {
    let address = |name| text(path, name).ok().filter(|text| !text.is_empty());
    ["user.xdg.origin.url", "user.xdg.referrer.url"].map(address)
}
