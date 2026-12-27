//! What came from the internet is in quarantine: an attribute says when it came and by which
//! program, and macOS looks at a program that has it before it is first opened.

use std::ffi::CStr;
use std::fs::Metadata;
use std::io;
use std::path::Path;

use rustix::fs::{XattrFlags, getxattr, lsetxattr};
use rustix::io::Errno;

const NAME: &CStr = c"com.apple.quarantine";
/// It is a line: a number, a time, the name of a program and a number again.
const LONGEST: usize = 4096;

#[derive(Debug)]
pub(crate) struct Mark(Vec<u8>);

pub(crate) fn mark_of(file: &Path) -> io::Result<Option<Mark>> {
    let mut value = vec![0; LONGEST];
    match getxattr(file, NAME, &mut value[..]) {
        Ok(length) => {
            value.truncate(length);
            Ok(Some(Mark(value)))
        }
        Err(Errno::NOATTR | Errno::NOTSUP) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// A folder has one too: an application is one.
pub(crate) fn has_marks(about: &Metadata) -> bool {
    about.is_file() || about.is_dir()
}

impl Mark {
    pub(crate) fn give(&self, to: &Path) -> io::Result<()> {
        match lsetxattr(to, NAME, &self.0, XattrFlags::empty()) {
            Err(Errno::NOTSUP) => Ok(()),
            done => Ok(done?),
        }
    }
}
