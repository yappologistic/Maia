//! The programs for archives as they are on Windows.

use std::borrow::Cow;
use std::ffi::OsString;
use std::path::Path;

/// What opens a compressed file that is no archive, for one who has nothing that does.
pub(crate) const UNPACKER: &str = "7z";

/// They do not ask for it, and take the language of the person.
pub(crate) const LANGUAGE: &str = "C.UTF-8";

/// Whether archives are read and written here, as bsdtar takes and prints only the names that the
/// person's language has letters for.
pub(crate) const IS_OWN: bool = true;

/// What is said when there is no 7z.
pub(crate) const NEEDS_SEVEN: &str = "This archive needs 7-Zip";

/// How long all that a program is told may be: 32 000 letters, less those of the program itself.
pub(crate) const LONGEST_COMMAND: usize = 24_000;

/// What `7z` is told whatever it does: to print and read what is no list as anybody else.
pub(crate) const SEVEN: &[&str] = &["-sccUTF-8"];

/// What they print with lines that end as they do elsewhere.
pub(crate) fn printed(out: &[u8]) -> Cow<'_, [u8]> {
    let mut plain = Vec::with_capacity(out.len());
    let mut rest = out;
    while let Some(at) = memchr::memmem::find(rest, b"\r\n") {
        let (line, after) = rest.split_at(at);
        plain.extend_from_slice(line);
        rest = after.get(1..).unwrap_or_default();
    }
    plain.extend_from_slice(rest);
    plain.into()
}

/// `path` as an archive has it: with `/` between its names.
pub(crate) fn stored(path: &Path) -> OsString {
    let mut stored = OsString::with_capacity(path.as_os_str().len());
    for part in path {
        if !stored.is_empty() {
            stored.push("/");
        }
        stored.push(part);
    }
    stored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_programs_print_and_paths_become_what_they_are_elsewhere() {
        assert_eq!(*printed(b"a\r\n\r\nb\rc\n\r\n"), *b"a\n\nb\rc\n\n");
        assert_eq!(stored(Path::new(r"a\b.txt")), "a/b.txt");
    }
}
