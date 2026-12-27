//! Which program makes which checksum. Only newer systems have those of Linux.

pub(crate) use super::super::unix::checksum::digits;
use crate::checksum::Kind;

pub(in crate::sys) fn program(kind: Kind) -> (&'static str, &'static [&'static str]) {
    match kind {
        Kind::Md5 => ("md5", &[]),
        Kind::Sha1 => ("shasum", &["-a", "1"]),
        Kind::Sha256 => ("shasum", &["-a", "256"]),
        Kind::Sha512 => ("shasum", &["-a", "512"]),
    }
}
