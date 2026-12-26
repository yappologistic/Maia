//! A second name for a file while the system throws it away. Should the system delete it, for
//! whatever reason, the file is still there by that name and gets its own back.

use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::io;
use std::path::{Path, PathBuf};

use super::super::wide;
use crate::files::is_elsewhere;
use crate::folder::Folder;

pub(super) struct Net {
    folder: Folder,
    /// Where the file was,
    path: PathBuf,
    /// and by what name it is there as well.
    second: OsString,
    rights: Permissions,
}

impl Net {
    /// Puts one below the file at `path`. `None` for what cannot have a second name: a folder, a
    /// link, or something on a disk that knows none.
    pub(super) fn below(path: &Path) -> Option<Self> {
        let whole = wide::whole(path).ok()?;
        let about = fs::symlink_metadata(&whole).ok()?;
        if !about.is_file() || is_elsewhere(&about) {
            return None;
        }
        // Whoever finds it, should the computer go off now, sees what it is.
        let mut second = OsString::from(".");
        second.push(path.file_name()?);
        second.push(".maia-kept");
        fs::hard_link(&whole, whole.with_file_name(&second)).ok()?;
        let net = Self {
            folder: Folder::hold(path.parent()?).ok()?,
            path: whole,
            second,
            rights: about.permissions(),
        };
        Some(net)
    }

    /// The file is well under another name, or was never touched.
    pub(super) fn take_away(self) {
        let _ = self.folder.remove_file(&self.second);
    }

    /// The file is gone: gives it back its name.
    pub(super) fn bring_back(self) -> io::Result<()> {
        let name = self.path.file_name().unwrap_or_default();
        self.folder.rename_new(&self.second, &self.folder, name)?;
        // Whoever deletes something that is read-only takes that from it first.
        let _ = fs::set_permissions(&self.path, self.rights);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_was_deleted_comes_back_and_no_second_name_stays() {
        let folder = std::env::temp_dir().join(format!("maia-net-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.txt");
        fs::write(&path, "precious").unwrap();
        let names = || fs::read_dir(&folder).unwrap().count();
        let net = Net::below(&path).unwrap();
        assert_eq!(names(), 2);
        net.take_away();
        assert_eq!(names(), 1);

        let net = Net::below(&path).unwrap();
        fs::remove_file(&path).unwrap();
        net.bring_back().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"precious");
        assert_eq!(names(), 1);

        // Something new that has its name by now is left alone.
        let net = Net::below(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&path, "new").unwrap();
        assert!(net.bring_back().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(
            fs::read(folder.join(".a.txt.maia-kept")).unwrap(),
            b"precious"
        );
        assert!(Net::below(&folder).is_none());
        fs::remove_dir_all(folder).unwrap();
    }
}
