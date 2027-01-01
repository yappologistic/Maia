//! The list of names that are not to be shown in a folder: a file in it called `.hidden` has one to a
//! line, as other programs of the desktop take it. It only says what is shown. Nothing that copies,
//! counts or deletes asks for it.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use maia_base::can;
use maia_base::folder::{Folder, Kind, Names};

/// What the file is called.
const LIST: &[u8] = b".hidden";
/// More of it is not read: it comes from whoever made the folder.
const MOST: u64 = 256 * 1024;

/// The names that the folder at `path` does not want shown, by what is in it. None on a system whose
/// own programs know no such list.
pub(crate) fn unseen(path: &Path, folder: &Folder, names: &Names) -> HashSet<Vec<u8>> {
    if !can::LISTS_HIDE {
        return HashSet::new();
    }
    let at = (0..names.len()).find(|&index| names.name(index) == LIST);
    // Never something that is no file, which could be waited for without end.
    let is_file = at.is_some_and(|at| matches!(names.size(folder, at), Ok((_, Kind::File))));
    let mut text = Vec::new();
    if is_file && let Ok(file) = std::fs::File::open(path.join(".hidden")) {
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
