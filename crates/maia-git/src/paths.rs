//! Paths as git writes them: from the top of the work tree, with `/` between the names on every
//! system.

use std::borrow::Cow;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use maia_base::names;

/// How many paths one command is given at most. Windows takes the least: 32767 letters in all.
pub(crate) const AT_ONCE: usize = 100;

/// The path that git writes as `bytes`.
pub(crate) fn from_git(bytes: &[u8]) -> PathBuf {
    let mut bytes = bytes.to_vec();
    if MAIN_SEPARATOR != '/' {
        exchange(&mut bytes, b'/', MAIN_SEPARATOR as u8);
    }
    names::from_bytes(bytes).into()
}

/// `path` as git writes it.
pub(crate) fn to_git(path: &Path) -> Cow<'_, [u8]> {
    bytes_to_git(path.as_os_str().as_encoded_bytes())
}

/// As [`to_git`], for a path by its bytes.
pub(crate) fn bytes_to_git(bytes: &[u8]) -> Cow<'_, [u8]> {
    if MAIN_SEPARATOR == '/' || !bytes.contains(&(MAIN_SEPARATOR as u8)) {
        return bytes.into();
    }
    let mut bytes = bytes.to_vec();
    exchange(&mut bytes, MAIN_SEPARATOR as u8, b'/');
    bytes.into()
}

/// `path` as git writes it, as text to be shown or put into a file.
pub(crate) fn text(path: &Path) -> String {
    String::from_utf8_lossy(&to_git(path)).into_owned()
}

fn exchange(bytes: &mut [u8], old: u8, new: u8) {
    for byte in bytes.iter_mut().filter(|byte| **byte == old) {
        *byte = new;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_the_separators_of_who_reads_it() {
        let path: PathBuf = ["src", "é a", "b.txt"].iter().collect();
        assert_eq!(*to_git(&path), *"src/é a/b.txt".as_bytes());
        assert_eq!(text(&path), "src/é a/b.txt");
        let back = from_git(&to_git(&path));
        assert_eq!(back.as_os_str(), path.as_os_str());
        assert_eq!(*to_git(Path::new("a.txt")), *b"a.txt");
        assert_eq!(*to_git(Path::new("")), *b"");
    }
}
