//! The tags of the Finder, and what browsers write on a download. Both are lists of texts.

use std::io;
use std::path::Path;

use rustix::io::Errno;

use super::super::attribute;
use super::plist;
use crate::tags::label;

const TAGS: &str = "com.apple.metadata:_kMDItemUserTags";
const FROM: &str = "com.apple.metadata:kMDItemWhereFroms";

/// The numbers the system has for our colours, in our order.
const COLOURS: [u8; 7] = [6, 7, 5, 2, 4, 3, 1];

/// What is said when a file has no such attribute.
pub(crate) const NONE: Errno = Errno::NOATTR;

/// The texts as they are written. That of a tag has the number of its colour in a second line.
fn texts(path: &Path, name: &str) -> io::Result<Vec<String>> {
    let bytes = attribute::read(path, name)?;
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    plist::texts(&bytes).ok_or_else(|| io::Error::other("its tags can't be read"))
}

fn word(text: &str) -> &str {
    text.split_once('\n').map_or(text, |(word, _)| word)
}

/// The tags of a file. An error when it has some that cannot be read.
pub(crate) fn tags(path: &Path) -> io::Result<Vec<String>> {
    let texts = texts(path, TAGS)?;
    let words = texts.iter().map(|text| word(text).trim());
    let words = words.filter(|word| !word.is_empty());
    Ok(words.map(str::to_owned).collect())
}

/// Gives the file exactly these. One it had keeps the colour a person gave it.
pub(crate) fn set_tags(path: &Path, tags: &[String]) -> io::Result<()> {
    let had = texts(path, TAGS)?;
    let written = |tag: &String| {
        let known = had.iter().find(|text| word(text) == tag);
        let colour = label(tag).and_then(|at| COLOURS.get(at));
        known.cloned().unwrap_or_else(|| match colour {
            Some(colour) => format!("{tag}\n{colour}"),
            None => tag.clone(),
        })
    };
    let texts: Vec<String> = tags.iter().map(written).collect();
    let bytes = (!texts.is_empty()).then(|| plist::of(&texts)).transpose()?;
    attribute::write(path, TAGS, bytes.as_deref())
}

/// The address a file was fetched from, and the page that linked to it.
pub(crate) fn origin(path: &Path) -> [Option<String>; 2] {
    let mut texts = texts(path, FROM)
        .unwrap_or_default()
        .into_iter()
        .map(|text| Some(text).filter(|text| !text.is_empty()));
    [texts.next().flatten(), texts.next().flatten()]
}
