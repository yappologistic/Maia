//! What a disk keeps of a file besides its bytes, name, dates and rights: extended attributes, the
//! person's tags and access lists among them.

use std::ffi::CStr;
use std::os::fd::BorrowedFd;

use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fsetxattr};
use rustix::io::Errno;

use crate::files::Attributes;

/// The most the names of a file's attributes may take; the kernel's own limit.
const MOST_NAMES: usize = 64 << 10;
/// The largest value the kernel stores.
const LARGEST_VALUE: usize = 64 << 10;

/// Copies them.
pub(crate) fn copy(from: BorrowedFd<'_>, to: BorrowedFd<'_>, which: Attributes) {
    let goes = |name: &[u8]| match which {
        Attributes::All => true,
        Attributes::OfACopy => !name.starts_with(b"security."),
        Attributes::Tags => name.starts_with(b"user."),
    };
    // Most files have none, and few have more than this.
    let mut few = [0_u8; 512];
    let mut many = Vec::new();
    let names: &[u8] = match flistxattr(from, &mut few[..]) {
        Ok(length) => few.get(..length).unwrap_or_default(),
        Err(Errno::RANGE) => {
            let size = flistxattr_query(from).unwrap_or(0).min(MOST_NAMES);
            many.resize(size, 0);
            match flistxattr(from, &mut many[..]) {
                Ok(length) => many.get(..length).unwrap_or_default(),
                Err(_) => return,
            }
        }
        Err(_) => return,
    };
    let mut value = Vec::new();
    for name in names.split_inclusive(|&byte| byte == 0) {
        if !goes(name) {
            continue;
        }
        let Ok(name) = CStr::from_bytes_with_nul(name) else {
            continue;
        };
        let size = fgetxattr_query(from, name).unwrap_or(0).min(LARGEST_VALUE);
        value.resize(size, 0);
        if let Ok(length) = fgetxattr(from, name, &mut value[..])
            && let Some(value) = value.get(..length)
        {
            let _ = fsetxattr(to, name, value, XattrFlags::empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::fd::AsFd;

    use super::*;

    #[test]
    fn a_file_gets_those_that_are_meant_for_it() {
        let folder = std::env::temp_dir().join(format!("maia-attributes-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let new = |name: &str| File::create(folder.join(name)).unwrap();
        let from = new("from");
        // Not every disk keeps them, and the second is not for everybody to write.
        let names = ["user.xdg.tags", "security.maia-test"];
        let empty = XattrFlags::empty();
        let has = names.map(|name| fsetxattr(&from, name, b"work", empty).is_ok());
        for (which, wanted) in [
            (Attributes::All, [true, true]),
            (Attributes::OfACopy, [true, false]),
            (Attributes::Tags, [true, false]),
        ] {
            let to = new("to");
            copy(from.as_fd(), to.as_fd(), which);
            let mut value = [0_u8; 8];
            let got = names.map(|name| fgetxattr(&to, name, &mut value[..]) == Ok(4));
            let wanted = [0, 1].map(|at| has[at] && wanted[at]);
            assert_eq!(got, wanted, "{which:?}");
            fs::remove_file(folder.join("to")).unwrap();
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
