//! A second name for a file while the system throws it away. Should the system delete it, for
//! whatever reason, the file is still there by that name and gets its own back.

use std::ffi::{OsStr, OsString};
use std::fs::{self, Permissions};
use std::io;
use std::path::{Path, PathBuf};

use super::super::wide;
use super::id_at;
use crate::files::is_elsewhere;
use crate::folder::{About, Folder};
use crate::names;

/// The end of a second name.
const KEPT: &[u8] = b".maia-kept";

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
        let second = second(path.file_name()?);
        let folder = Folder::hold(path.parent()?).ok()?;
        fs::hard_link(&whole, whole.with_file_name(&second)).ok()?;
        let net = Self {
            folder,
            path: whole,
            second,
            rights: about.permissions(),
        };
        Some(net)
    }

    /// Takes the net away when the file is still where it was, or `there` in the bin. Else the
    /// system deleted it: gives it its name back, and says so. When something new has that name by
    /// now, or it cannot be told which file it is, the second name stays and is told.
    pub(super) fn settle(self, there: Option<&Path>) -> io::Result<()> {
        let second = self.path.with_file_name(&self.second);
        let is_it = |path: &Path| match (id_at(path), id_at(&second)) {
            (Ok(there), Ok(ours)) => there == ours,
            _ => false,
        };
        if there.is_some_and(is_it) || is_it(&self.path) {
            // A name that stays is taken away the next time.
            let _ = self.folder.remove_file(&self.second);
            return Ok(());
        }
        Err(io::Error::other(match self.bring_back() {
            Ok(()) => "Windows deleted it instead of keeping it, so it was brought back".to_owned(),
            Err(error) => format!(
                "Windows did not keep it, and it cannot have its name back ({error}). It is now at \
                 “{}”",
                wide::plain(&second).display()
            ),
        }))
    }

    fn bring_back(self) -> io::Result<()> {
        let name = self.path.file_name().unwrap_or_default();
        self.folder.rename_new(&self.second, &self.folder, name)?;
        // Whoever deletes something that is read-only takes that from it first.
        let _ = fs::set_permissions(&self.path, self.rights);
        Ok(())
    }
}

/// The second name of a file called `name`. Whoever finds it sees what it is.
fn second(name: &OsStr) -> OsString {
    names::from_bytes([b".", name.as_encoded_bytes(), KEPT].concat())
}

/// Where the second name of what is at `path` is, should it have one.
pub(super) fn second_of(path: &Path) -> Option<PathBuf> {
    Some(path.with_file_name(second(path.file_name()?)))
}

/// Settles what is at `left`, a second name from a run that ended before its time. It goes when the
/// file has another name, there or in the bin. The last name of a file never goes: that file gets
/// its own back.
pub(super) fn settle_left(left: &Path) -> io::Result<()> {
    let name = left.file_name().unwrap_or_default();
    let own = name.as_encoded_bytes().strip_prefix(b".");
    let own = own.and_then(|own| own.strip_suffix(KEPT));
    let own = own.ok_or(io::ErrorKind::InvalidFilename)?;
    let folder = Folder::hold(left.parent().unwrap_or(left))?;
    let file = fs::File::open(wide::whole(left)?)?;
    if About::of(&file)?.links > 1 {
        return folder.remove_file(name);
    }
    drop(file);
    folder.rename_new(name, &folder, &names::from_bytes(own.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_was_deleted_comes_back_and_no_second_name_stays() {
        let folder = std::env::temp_dir().join(format!("maia-net-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.txt");
        fs::write(&path, "precious").unwrap();
        let names = || fs::read_dir(&folder).unwrap().count();
        let net = Net::below(&path).unwrap();
        assert_eq!(names(), 2);
        net.settle(None).unwrap();
        assert_eq!(names(), 1);

        let net = Net::below(&path).unwrap();
        let bin = folder.join("bin");
        fs::rename(&path, &bin).unwrap();
        net.settle(Some(&bin)).unwrap();
        assert_eq!(names(), 1);
        fs::rename(&bin, &path).unwrap();

        let net = Net::below(&path).unwrap();
        fs::remove_file(&path).unwrap();
        let said = net.settle(None).unwrap_err().to_string();
        assert!(said.contains("brought back"), "{said}");
        assert_eq!(fs::read(&path).unwrap(), b"precious");
        assert_eq!(names(), 1);

        // Something new that has its name by now is left alone, and so is the old one.
        let net = Net::below(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&path, "new").unwrap();
        let said = net.settle(Some(&path)).unwrap_err().to_string();
        assert!(said.contains(".a.txt.maia-kept"), "{said}");
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(
            fs::read(folder.join(".a.txt.maia-kept")).unwrap(),
            b"precious"
        );
        assert!(Net::below(&folder).is_none());

        // Left by a run that ended: the last name of a file stays, and any other goes.
        let left = second_of(&path).unwrap();
        assert!(settle_left(&left).is_err());
        fs::remove_file(&path).unwrap();
        settle_left(&left).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"precious");
        assert_eq!(names(), 1);
        fs::hard_link(&path, &left).unwrap();
        fs::rename(&path, &bin).unwrap();
        settle_left(&left).unwrap();
        assert_eq!(fs::read(&bin).unwrap(), b"precious");
        assert_eq!(names(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
