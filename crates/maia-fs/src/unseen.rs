//! The list of names that are not to be shown in a folder: a file in it called `.hidden` has one to a
//! line, as other programs of the desktop take it. It only says what is shown. Nothing that copies,
//! counts or deletes asks for it.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io::Read;

use maia_base::can;
use maia_base::folder::{Folder, Names};

/// What the file is called.
const LIST: &str = ".hidden";
/// More of it is not read: it comes from whoever made the folder.
const MOST: u64 = 256 * 1024;

/// The names that `folder` does not want shown, by what is in it. None on a system whose own programs
/// know no such list.
pub(crate) fn unseen(folder: &Folder, names: &Names) -> HashSet<Vec<u8>> {
    if !can::LISTS_HIDE {
        return HashSet::new();
    }
    let mut text = Vec::new();
    // What was opened is asked what it is, and not its name before: a pipe may have taken its place,
    // and that could be waited for without end.
    if (0..names.len()).any(|index| names.name(index) == LIST.as_bytes())
        && let Ok(file) = folder.file(OsStr::new(LIST))
        && file.metadata().is_ok_and(|about| about.is_file())
    {
        // What was read before a fault still counts.
        let _ = file.take(MOST).read_to_end(&mut text);
    }
    parse(&text)
}

fn parse(text: &[u8]) -> HashSet<Vec<u8>> {
    let lines = text.split(|byte| *byte == b'\n');
    let lines = lines.map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    lines
        .filter(|line| !line.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}
