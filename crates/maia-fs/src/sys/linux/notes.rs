//! Tags as KDE's file managers write them, and what browsers write on a download.

use std::io;
use std::path::Path;

use rustix::io::Errno;

use super::super::attribute;
use crate::tags::parse;

const TAGS: &str = "user.xdg.tags";

/// What is said when a file has no such attribute.
pub(crate) const NONE: Errno = Errno::NODATA;

fn text(path: &Path, name: &str) -> Option<String> {
    let text = attribute::read(path, name)?;
    let text = String::from_utf8_lossy(&text);
    let text = text.trim_end_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The tags of a file.
pub(crate) fn tags(path: &Path) -> Vec<String> {
    let text = text(path, TAGS);
    text.map(|text| parse(&text)).unwrap_or_default()
}

/// Gives the file exactly these.
pub(crate) fn set_tags(path: &Path, tags: &[String]) -> io::Result<()> {
    let text = (!tags.is_empty()).then(|| tags.join(","));
    attribute::write(path, TAGS, text.as_deref().map(str::as_bytes))
}

/// The address a file was fetched from, and the page that linked to it.
pub(crate) fn origin(path: &Path) -> [Option<String>; 2] {
    ["user.xdg.origin.url", "user.xdg.referrer.url"].map(|name| text(path, name))
}
