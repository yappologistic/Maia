//! Text and errors as the system has them.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};

use windows::core::{HSTRING, PCWSTR};

/// `text` for the system, with its end marked. A nul within would end it early, so it is refused.
pub(super) fn text(text: &OsStr) -> io::Result<HSTRING> {
    let wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "it holds a nul",
        ));
    }
    Ok(HSTRING::from_wide(&wide))
}

/// `path` for the system: see [`whole`].
pub(super) fn path(path: &Path) -> io::Result<HSTRING> {
    text(whole(path)?.as_os_str())
}

/// `path`, absolute and written so that it may be longer than 260 letters and a name such as
/// `con` or one that ends in a dot is only a name.
pub(super) fn whole(path: &Path) -> io::Result<PathBuf> {
    if let Some(whole) = already_whole(path) {
        return Ok(whole);
    }
    let path = std::path::absolute(path)?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let is = |start: &str| {
        wide.iter()
            .copied()
            .take(start.len())
            .eq(start.encode_utf16())
    };
    if is(r"\\?\") || is(r"\\.\") {
        return Ok(path);
    }
    let whole = if is(r"\\") {
        let mut whole = OsString::from(r"\\?\UNC\");
        whole.push(OsString::from_wide(wide.get(2..).unwrap_or_default()));
        whole
    } else {
        let mut whole = OsString::from(r"\\?\");
        whole.push(path);
        whole
    };
    Ok(whole.into())
}

/// The same of a path that only has to be written otherwise. The system is not asked: it would
/// take the dot off the end of a name that has one, and so give the path of another file.
fn already_whole(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let Some(Component::Prefix(start)) = parts.next() else {
        return None;
    };
    let start = match start.kind() {
        Prefix::Disk(_) => {
            let mut whole = OsString::from(r"\\?\");
            whole.push(start.as_os_str());
            whole
        }
        Prefix::UNC(server, share) => {
            let mut whole = OsString::from(r"\\?\UNC\");
            whole.push(server);
            whole.push(r"\");
            whole.push(share);
            whole
        }
        _ => return Some(path.to_owned()),
    };
    if parts.next() != Some(Component::RootDir) {
        return None;
    }
    let mut whole = start;
    let mut is_bare = true;
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        whole.push(r"\");
        whole.push(name);
        is_bare = false;
    }
    if is_bare {
        whole.push(r"\");
    }
    Some(whole.into())
}

/// A pointer to `text`, which has to live as long as it.
pub(super) fn pointer(text: &HSTRING) -> PCWSTR {
    PCWSTR(text.as_ptr())
}

/// `path` as a person knows it, without the `\\?\` that some calls answer with.
pub(super) fn plain(path: &Path) -> PathBuf {
    let bytes = path.as_os_str().as_encoded_bytes();
    if let Some(share) = bytes.strip_prefix(br"\\?\UNC\") {
        let mut plain = OsString::from(r"\\");
        plain.push(super::disk::name(share.to_vec()));
        return plain.into();
    }
    match bytes.strip_prefix(br"\\?\") {
        Some(rest) if rest.get(1) == Some(&b':') => super::disk::name(rest.to_vec()).into(),
        _ => path.to_owned(),
    }
}

/// An error of the system as one of the standard library, which knows its kind.
pub(super) fn error(error: &windows::core::Error) -> io::Error {
    let code = error.code().0 as u32;
    // An error of the older calls inside one of the newer: 0x8007 and its number.
    if code >> 16 == 0x8007 {
        io::Error::from_raw_os_error((code & 0xffff) as i32)
    } else {
        io::Error::other(error.message())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_whole_with_every_letter_of_its_names() {
        for (path, expected) in [
            (r"C:\x\notes.", r"\\?\C:\x\notes."),
            (r"C:/x./y /con", r"\\?\C:\x.\y \con"),
            (r"C:\", r"\\?\C:\"),
            (r"C:\x\..\y", r"\\?\C:\y"),
            (r"\\server\share\a.", r"\\?\UNC\server\share\a."),
            (r"\\?\C:\x", r"\\?\C:\x"),
        ] {
            assert_eq!(
                whole(Path::new(path)).unwrap(),
                Path::new(expected),
                "{path}"
            );
        }
        assert!(whole(Path::new("x")).unwrap().is_absolute());
    }
}
