//! Paths as `file://` addresses, the way every desktop passes files around.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The `file://` address of an absolute path. Any byte a name may hold comes back from it.
pub fn from_path(path: &Path) -> String {
    let bytes = path.as_os_str().as_bytes();
    let mut out = String::with_capacity(bytes.len() + 16);
    out.push_str("file://");
    for &byte in bytes {
        push_escaped(&mut out, byte, b"/-_.~");
    }
    out
}

/// `bytes` with everything but letters, digits and `-._~` as `%XX`, for one part of an address.
pub fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        push_escaped(&mut out, byte, b"-._~");
    }
    out
}

fn push_escaped(out: &mut String, byte: u8, plain: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if byte.is_ascii_alphanumeric() || plain.contains(&byte) {
        out.push(byte as char);
        return;
    }
    out.push('%');
    for digit in [byte >> 4, byte & 15] {
        out.push(HEX.get(digit as usize).copied().unwrap_or(b'0') as char);
    }
}

/// The local path a `file://` address names. One that names another host (`file://server/x`),
/// no absolute path (`file://--option`) or a nul names nothing here.
pub fn to_path(uri: &str) -> Option<PathBuf> {
    let uri = uri.trim();
    let scheme = uri.get(..7)?;
    let rest = uri.get(7..)?;
    if !scheme.eq_ignore_ascii_case("file://") {
        return None;
    }
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = unescape(rest);
    (rest.starts_with('/') && !path.contains(&0)).then(|| OsString::from_vec(path).into())
}

/// `%XX` turned back into the byte it stands for; anything else as it is.
pub fn unescape(text: impl AsRef<[u8]>) -> Vec<u8> {
    let digit = |byte: Option<&u8>| byte.and_then(|&byte| (byte as char).to_digit(16));
    let bytes = text.as_ref();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte == b'%'
            && let (Some(high), Some(low)) = (digit(bytes.get(at + 1)), digit(bytes.get(at + 2)))
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_absolute_paths_are_named() {
        assert_eq!(to_path("file://--uninstall"), None);
        assert_eq!(to_path("file://server/share/x"), None);
        assert_eq!(to_path("file://"), None);
        assert_eq!(to_path("smb://nas/x"), None);
        assert_eq!(to_path("file:///a%00b"), None);
        assert_eq!(to_path("é"), None);
        assert_eq!(to_path("file://localhost/a%20b"), Some("/a b".into()));
        // Only two hex digits are an escape; a sign is not one.
        assert_eq!(to_path("file:///a%+1b"), Some("/a%+1b".into()));
        assert_eq!(to_path("file:///100%"), Some("/100%".into()));
    }

    #[test]
    fn any_name_comes_back_from_its_address() {
        let every: Vec<u8> = (1..=255).collect();
        let path = PathBuf::from(OsString::from_vec([b"/dir/", every.as_slice()].concat()));
        let uri = from_path(&path);
        assert!(uri.is_ascii() && !uri.contains(' '));
        assert_eq!(to_path(&uri), Some(path));
        assert_eq!(escape("a/é.x".as_bytes()), "a%2F%C3%A9.x");
        assert_eq!(unescape("Photos/a%20b.jpg"), b"Photos/a b.jpg");
    }
}
