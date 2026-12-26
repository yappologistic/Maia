//! Checksums as the system works them out.

use std::io;

use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_MD5_ALG_HANDLE, BCRYPT_SHA1_ALG_HANDLE,
    BCRYPT_SHA256_ALG_HANDLE, BCRYPT_SHA512_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
    BCryptFinishHash, BCryptHashData,
};

use super::wide;

/// How one is worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they are known by these names")]
pub enum Way {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Way {
    fn handle(self) -> BCRYPT_ALG_HANDLE {
        match self {
            Self::Md5 => BCRYPT_MD5_ALG_HANDLE,
            Self::Sha1 => BCRYPT_SHA1_ALG_HANDLE,
            Self::Sha256 => BCRYPT_SHA256_ALG_HANDLE,
            Self::Sha512 => BCRYPT_SHA512_ALG_HANDLE,
        }
    }

    fn bytes(self) -> usize {
        match self {
            Self::Md5 => 16,
            Self::Sha1 => 20,
            Self::Sha256 => 32,
            Self::Sha512 => 64,
        }
    }
}

/// A checksum on its way.
#[derive(Debug)]
pub struct Digest {
    way: Way,
    hash: BCRYPT_HASH_HANDLE,
}

fn done(status: NTSTATUS) -> io::Result<()> {
    status.ok().map_err(|error| wide::error(&error))
}

impl Digest {
    /// The one of nothing.
    pub fn new(way: Way) -> io::Result<Self> {
        let mut hash = BCRYPT_HASH_HANDLE::default();
        // SAFETY: the ways are constants of the system that are always open, the system finds the
        // memory it needs itself, and the answer goes to `hash` alone.
        done(unsafe { BCryptCreateHash(way.handle(), &raw mut hash, None, None, 0) })?;
        Ok(Self { way, hash })
    }

    /// Takes in what comes next.
    pub fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        // SAFETY: the hash is open until this is dropped, and the bytes live through the call.
        done(unsafe { BCryptHashData(self.hash, bytes, 0) })
    }

    /// Its bytes.
    pub fn end(self) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; self.way.bytes()];
        // SAFETY: the hash is open, and nothing is added to it any more. The room is as large as
        // the system wants it for this way.
        done(unsafe { BCryptFinishHash(self.hash, &mut bytes, 0) })?;
        Ok(bytes)
    }
}

impl Drop for Digest {
    fn drop(&mut self) {
        // SAFETY: it was opened by `new`, once, and is used no more.
        let _ = unsafe { BCryptDestroyHash(self.hash) };
    }
}
