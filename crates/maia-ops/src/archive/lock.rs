//! How an archive is locked, as what is added to it must be locked the same way.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use maia_base::names::from_bytes;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::contents;
use super::edit::Shape;
use super::listing::locked_in;
use super::{LONGEST_LISTING, Lock, Secret, run, seven};

/// How what is in an archive is encrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Locked {
    No,
    ZipCrypto,
    ZipAes,
    /// A 7z, its names too when `names`.
    Seven {
        names: bool,
    },
}

impl Locked {
    /// How bsdtar is told to lock a zip so.
    pub(super) fn option(self) -> Option<&'static str> {
        match self {
            Self::ZipAes => Some("zip:encryption=aes256"),
            Self::ZipCrypto => Some("zip:encryption=zipcrypt"),
            Self::No | Self::Seven { .. } => None,
        }
    }

    /// How 7z is told to lock what it adds so. It asks for the password.
    pub(super) fn args(self) -> &'static [&'static str] {
        match self {
            Self::No => &[],
            Self::ZipAes => &["-p", "-mem=AES256"],
            Self::ZipCrypto => &["-p", "-mem=ZipCrypto"],
            Self::Seven { names: true } => &["-p", "-mhe=on"],
            Self::Seven { names: false } => &["-p"],
        }
    }
}

/// How `archive` is locked, and a locked file in it to try the password on. A 7z that hides its
/// names is listed only with the right password, so that is tried here.
pub(super) fn of(
    archive: &Path,
    shape: Shape,
    tools: &Tools,
    password: Option<&Secret>,
    cancel: &Cancel,
) -> io::Result<(Locked, Option<OsString>)> {
    match shape {
        Shape::Tar => Ok((Locked::No, None)),
        Shape::Zip => {
            let contents = contents::of(archive)?;
            Ok(contents.as_deref().map_or((Locked::No, None), zip))
        }
        Shape::Seven => {
            // Without 7z nothing locked can be read either, and reading it says so.
            let Ok(tool) = seven(tools) else {
                return Ok((Locked::No, None));
            };
            let list = |tool: maia_base::tool::Tool, password| {
                let tool = tool.args(["l", "-slt", "-ba", "-t7z", "--"]).arg(archive);
                run(tool, password, LONGEST_LISTING, cancel)
            };
            let answer = list(tool, None)?;
            if answer.ok() {
                let probe = locked_in(&answer.out);
                let how = match probe {
                    Some(_) => Locked::Seven { names: false },
                    None => Locked::No,
                };
                return Ok((how, probe));
            }
            if password.is_none() || !list(seven(tools)?, password)?.ok() {
                return Err(Lock::error(password));
            }
            Ok((Locked::Seven { names: true }, None))
        }
    }
}

/// How the files in a zip with these `contents` are locked, and the smallest of those that are.
fn zip(contents: &[u8]) -> (Locked, Option<OsString>) {
    /// The method an entry with AES has in the place of its own.
    const AES: usize = 99;
    let mut how = Locked::No;
    let mut smallest: Option<(u64, &[u8])> = None;
    let locked = contents::entries(contents).filter(|entry| entry.is_locked());
    for entry in locked.filter(|entry| !entry.name().ends_with(b"/")) {
        if entry.method() == AES {
            how = Locked::ZipAes;
        } else if how == Locked::No {
            how = Locked::ZipCrypto;
        }
        let size = entry.size().unwrap_or(u64::MAX);
        if smallest.is_none_or(|(known, _)| size < known) {
            smallest = Some((size, entry.name()));
        }
    }
    (how, smallest.map(|(_, name)| from_bytes(name.to_vec())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entry of a table of contents.
    fn entry(name: &str, flags: u8, method: u8, size: u8) -> Vec<u8> {
        let mut entry = b"PK\x01\x02".to_vec();
        entry.resize(46, 0);
        entry[8] = flags;
        entry[10] = method;
        entry[24] = size;
        entry[28] = name.len() as u8;
        entry[30] = 3;
        entry.extend_from_slice(name.as_bytes());
        entry.extend_from_slice(&[9; 3]);
        entry
    }

    #[test]
    fn the_smallest_locked_file_is_found() {
        let open = entry("open", 0, 8, 1);
        let folder = entry("d/", 1, 0, 0);
        let (big, small) = (entry("big", 1, 8, 9), entry("small", 1, 99, 2));
        assert_eq!(
            zip(&[open.clone(), folder.clone()].concat()),
            (Locked::No, None)
        );
        let crypto = zip(&[open.clone(), big.clone()].concat());
        assert_eq!(crypto, (Locked::ZipCrypto, Some("big".into())));
        for all in [
            [&open, &folder, &small, &big],
            [&big, &small, &open, &folder],
        ] {
            let all: Vec<u8> = all.into_iter().flatten().copied().collect();
            assert_eq!(zip(&all), (Locked::ZipAes, Some("small".into())));
            for length in 0..all.len() {
                zip(&all[..length]);
            }
        }
    }
}
