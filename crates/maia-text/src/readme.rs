//! The README of a folder, whose start is shown above its files.

use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;

use maia_base::files::open_here;

use crate::encoding::Written;
use crate::markdown::Page;

/// Bytes read of a README. Only its start is shown at first, and few are longer.
const MOST_BYTES: u64 = 64 << 10;

/// The names of one, the best first.
const NAMES: [&str; 5] = [
    "readme.md",
    "readme.markdown",
    "readme",
    "readme.txt",
    "readme.mdown",
];

/// The README among the files of a folder, by its place among them. Leave the folders out.
pub fn find<'a>(files: impl IntoIterator<Item = &'a OsStr>) -> Option<usize> {
    let rank = |name: &OsStr| {
        let name = name.as_encoded_bytes();
        NAMES
            .iter()
            .position(|known| known.as_bytes().eq_ignore_ascii_case(name))
    };
    let files = files.into_iter().enumerate();
    let ranked = files.filter_map(|(at, name)| Some((rank(name)?, at)));
    ranked.min().map(|(_, at)| at)
}

/// A README, or its start, ready to be laid out. `None` when there is nothing to read in it. For a
/// worker.
pub fn read(path: &Path) -> Option<Page> {
    let mut bytes = Vec::new();
    let file = open_here(path)?;
    file.take(MOST_BYTES).read_to_end(&mut bytes).ok()?;
    let written = Written::of(&bytes)?;
    let start = bytes.strip_prefix(written.mark()).unwrap_or(&bytes);
    let mut text = written.encoding.read(start).into_owned();
    if bytes.len() as u64 >= MOST_BYTES {
        // Up to the last line that is there whole.
        text.truncate(memchr::memrchr(b'\n', text.as_bytes()).unwrap_or(text.len()));
    }
    (!text.trim().is_empty()).then(|| Page::read(&text, path.parent()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn the_best_name_is_taken() {
        let find = |names: &[&str]| find(names.iter().map(OsStr::new));
        assert_eq!(find(&["a", "readme.txt", "README.md", "Readme"]), Some(2));
        assert_eq!(find(&["README", "readme"]), Some(0));
        assert_eq!(find(&["readme.md.bak", "readme2", "README.rst"]), None);
    }

    #[test]
    fn a_readme_is_read_when_there_is_something_in_it() {
        let folder = Folder::new();
        let read = |path: &Path| read(path).map(|page| page.text);
        assert_eq!(
            read(&folder.file("a", "# Title\n")).as_deref(),
            Some("# Title\n")
        );
        assert_eq!(
            read(&folder.file("a", b"\xff\xfeh\0i\0")).as_deref(),
            Some("hi")
        );
        assert_eq!(read(&folder.file("a", "\n\n \n")), None);
        assert_eq!(read(&folder.file("a", b"\0\x01\x02")), None);
        let long = read(&folder.file("a", "A line of it.\n".repeat(9000))).unwrap();
        assert!(long.len() < MOST_BYTES as usize && long.ends_with("A line of it."));
        let pipe = folder.at("pipe");
        maia_testkit::pipe(&pipe);
        assert_eq!(read(&pipe), None, "without waiting for a writer");
    }
}
