//! Which program makes which checksum.

pub(crate) use super::super::unix::checksum::digits;
use crate::checksum::Kind;

pub(in crate::sys) fn program(kind: Kind) -> (&'static str, &'static [&'static str]) {
    let name = match kind {
        Kind::Md5 => "md5sum",
        Kind::Sha1 => "sha1sum",
        Kind::Sha256 => "sha256sum",
        Kind::Sha512 => "sha512sum",
    };
    (name, &[])
}
