//! Tags and where a download came from, in streams of the file. Browsers write one as well.

use std::io;
use std::path::Path;

use maia_base::own::streams;

use crate::tags::parse;

const TAGS: &str = "maia.tags";
const FROM: &str = "Zone.Identifier";
/// What is longer is not meant for people.
const LONGEST: u64 = 64 << 10;

fn text(path: &Path, name: &str) -> io::Result<String> {
    let text = streams::read(path, name, LONGEST + 1)?.unwrap_or_default();
    if text.len() as u64 > LONGEST {
        return Err(io::Error::other("its tags can't be read"));
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The tags of a file. An error when it has some that cannot be read.
pub(crate) fn tags(path: &Path) -> io::Result<Vec<String>> {
    Ok(parse(&text(path, TAGS)?))
}

/// Gives the file exactly these.
pub(crate) fn set_tags(path: &Path, tags: &[String]) -> io::Result<()> {
    if tags.is_empty() && text(path, TAGS).is_ok_and(|text| text.is_empty()) {
        return Ok(());
    }
    // Without tags it is left with nothing in it. Deleting is what is done to files.
    if streams::write(path, TAGS, tags.join(",").as_bytes())? {
        Ok(())
    } else {
        Err(io::Error::other("This drive can't keep tags"))
    }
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
