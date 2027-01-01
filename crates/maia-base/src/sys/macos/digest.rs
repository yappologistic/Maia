//! Checksums as the system works them out.

use std::ffi::c_void;
use std::io::{self, Read};

/// How much is taken in at once.
const AT_ONCE: usize = 1 << 16;

/// What `CC_SHA256_CTX` is in `CommonDigest.h`.
#[repr(C)]
#[derive(Debug, Default)]
struct Context {
    count: [u32; 2],
    hash: [u32; 8],
    buffer: [u32; 16],
}

// They are in the library that every program has.
unsafe extern "C" {
    fn CC_SHA256_Init(context: *mut Context) -> i32;
    fn CC_SHA256_Update(context: *mut Context, data: *const c_void, length: u32) -> i32;
    fn CC_SHA256_Final(sum: *mut u8, context: *mut Context) -> i32;
}

/// The SHA-256 of all that `from` has to read.
pub fn sha256(mut from: impl Read) -> io::Result<[u8; 32]> {
    let (mut context, mut sum) = (Context::default(), [0; 32]);
    let mut buffer = vec![0; AT_ONCE];
    // SAFETY: the context is as large as the system has it, and is this function's alone.
    unsafe { CC_SHA256_Init(&raw mut context) };
    loop {
        let part = match from.read(&mut buffer) {
            Ok(count) => buffer.get(..count).unwrap_or_default(),
            Err(why) if why.kind() == io::ErrorKind::Interrupted => continue,
            Err(why) => return Err(why),
        };
        if part.is_empty() {
            break;
        }
        // SAFETY: the context was begun above, and the bytes live through the call. There are never
        // more of them than `AT_ONCE`.
        unsafe { CC_SHA256_Update(&raw mut context, part.as_ptr().cast(), part.len() as u32) };
    }
    // SAFETY: as above, and a sum has 32 bytes.
    unsafe { CC_SHA256_Final(sum.as_mut_ptr(), &raw mut context) };
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_those_of_the_standard() {
        let is = |bytes: &[u8], sum: &str| {
            let ours = sha256(bytes).unwrap();
            let pairs = sum.as_bytes().as_chunks::<2>().0;
            let theirs = pairs.iter().map(|pair| {
                let pair = std::str::from_utf8(pair).unwrap();
                u8::from_str_radix(pair, 16).unwrap()
            });
            ours.into_iter().eq(theirs)
        };
        // FIPS 180-2, appendix B.
        assert!(is(
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        ));
        assert!(is(
            &vec![b'a'; 1_000_000],
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        ));
    }
}
