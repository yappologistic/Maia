//! Checksums of a file, by what the system has for them, and a pasted one to compare with: how long
//! it is says which kind it is.

use std::fs;
use std::io;
use std::path::Path;

use maia_base::files::open_plain;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::sys;

/// A kind of checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they are known by these names")]
pub enum Kind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Kind {
    /// Every kind, the ones download pages have most in the middle.
    pub const ALL: [Self; 4] = [Self::Md5, Self::Sha1, Self::Sha256, Self::Sha512];

    /// "SHA-256".
    pub fn label(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
        }
    }

    fn digits(self) -> usize {
        match self {
            Self::Md5 => 32,
            Self::Sha1 => 40,
            Self::Sha256 => 64,
            Self::Sha512 => 128,
        }
    }

    /// The kind that `checksum` is, by its length.
    pub fn of(checksum: &str) -> Option<Self> {
        if !checksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let long = |kind: &Self| kind.digits() == checksum.len();
        Self::ALL.into_iter().find(long)
    }
}

/// The digits of a pasted checksum, in lower case: "SHA256 (x.iso) = AB…", "sha256:ab…", "ab…  x.iso"
/// and groups with spaces between them all come down to them.
pub fn digits(pasted: &str) -> String {
    let ends = |letter: char| letter.is_whitespace() || matches!(letter, ':' | '=');
    let whole = pasted.split(ends).find(|word| Kind::of(word).is_some());
    let digits = whole.map_or_else(
        || {
            let text = pasted
                .rsplit_once(" = ")
                .map_or(pasted, |(_, digits)| digits);
            text.split_whitespace().collect()
        },
        str::to_owned,
    );
    digits.to_ascii_lowercase()
}

/// Works out the checksum of the file at `path`, which takes as long as reading all of it.
pub fn of_file(path: &Path, kind: Kind, tools: &Tools, cancel: &Cancel) -> io::Result<String> {
    // Opened here, so that no name is ever taken for an option, nor escaped in the answer.
    let Some(file) = open_plain(path) else {
        // Why not: it is gone, it is a folder or a pipe, or it may not be read.
        return Err(match fs::metadata(path) {
            Err(error) => error,
            Ok(about) if !about.is_file() => io::Error::other("only files have checksums"),
            Ok(_) => io::ErrorKind::PermissionDenied.into(),
        });
    };
    let digits = sys::checksum::digits(file, kind, tools, cancel)?;
    if cancel.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if Kind::of(&digits) == Some(kind) {
        Ok(digits.to_ascii_lowercase())
    } else {
        Err(io::Error::other("its tool gave no checksum"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    const ABC: [(Kind, &str); 4] = [
        (Kind::Md5, "900150983cd24fb0d6963f7d28e17f72"),
        (Kind::Sha1, "a9993e364706816aba3e25717850c26c9cd0d89d"),
        (
            Kind::Sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            Kind::Sha512,
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
    ];

    #[test]
    fn known_values_come_out() {
        let f = Fixture::new("checksum");
        let name = f.odd("-we\nird\\ name.txt", "-weird name.txt");
        let odd = f.write(name, "abc");
        let (tools, cancel) = (Tools::system(), Cancel::new());
        for (kind, digits) in ABC {
            assert_eq!(Kind::of(digits), Some(kind));
            assert_eq!(of_file(&odd, kind, &tools, &cancel).unwrap(), digits);
        }
        let error = |path: &str| of_file(&f.path(path), Kind::Md5, &tools, &cancel).unwrap_err();
        assert_eq!(error("gone").kind(), io::ErrorKind::NotFound);
        assert!(error("").to_string().contains("only files"));
        cancel.cancel();
        assert!(of_file(&odd, Kind::Md5, &tools, &cancel).is_err());
    }

    #[test]
    fn a_pasted_one_comes_down_to_its_digits() {
        let (_, sha) = ABC[2];
        let groups = sha.as_bytes().chunks(8);
        let groups: Vec<&str> = groups.map(|group| str::from_utf8(group).unwrap()).collect();
        for pasted in [
            format!("  {}  ", sha.to_uppercase()),
            format!("{sha}  ubuntu.iso"),
            format!("SHA256 (ubuntu.iso) = {sha}"),
            format!("sha256:{sha}"),
            format!("SHA-256: {sha}"),
            format!("{sha}  a = b.iso"),
            groups.join(" "),
        ] {
            assert_eq!(digits(&pasted), sha);
        }
        assert_eq!(Kind::of(&digits("not a checksum")), None);
        assert_eq!(Kind::of(&"x".repeat(32)), None);
    }
}
