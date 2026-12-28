//! One file put in the place of another, with all that is not its content taken over.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::files::{Attributes, copy_attributes};
use maia_base::folder::Folder;
use maia_base::say;
use rustix::fs::{
    AtFlags, Gid, Mode, OFlags, RenameFlags, Stat, Uid, fchmod, fchown, fstat, fsync, linkat,
    openat, renameat, renameat_with, unlinkat,
};
use rustix::io::Errno;

use crate::edit::{Doubt, Unsaved};

/// Names tried until one is free.
const NUMBERS: u32 = 1000;

/// A new file, written and on the disk, that is not yet in its place.
pub(crate) struct Replacement {
    folder: Arc<Folder>,
    at: PathBuf,
    part: OsString,
    target: OsString,
    file: File,
    /// The part is still ours to take away.
    is_waiting: bool,
}

/// The old file, moved aside. It is deleted with this, unless it was taken elsewhere.
pub(crate) struct Old {
    folder: Arc<Folder>,
    at: PathBuf,
    name: OsString,
    target: OsString,
    is_to_go: bool,
}

impl Replacement {
    /// Writes `bytes` beside `target`, with the owner, permissions and attributes that has.
    pub(crate) fn write(target: &Path, bytes: &[u8], agreed: &[Doubt]) -> Result<Self, Unsaved> {
        let (at, name) = target
            .parent()
            .zip(target.file_name())
            .ok_or(io::ErrorKind::InvalidInput)
            .map_err(io::Error::from)?;
        let folder = Arc::new(Folder::open(at, true)?);
        // From a descriptor, so that all of it is of one file.
        let read = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let old = match openat(&folder, name, read, Mode::empty()) {
            Ok(old) => Some(File::from(old)),
            Err(Errno::NOENT) => None,
            Err(error) => return Err(io::Error::from(error).into()),
        };
        // Without an old one it is a file as any other, which others may read when the person has
        // it so. Else it is closed to them until it has the permissions of the old one.
        let mode = if old.is_some() { 0o600 } else { 0o666 };
        let made = create_beside(&folder, Mode::from_raw_mode(mode));
        let (part, file) = made.map_err(Unsaved::beside)?;
        let new = Self {
            folder,
            at: at.to_owned(),
            part,
            target: name.to_owned(),
            file,
            is_waiting: true,
        };
        if let Some(old) = old {
            let about = fstat(&old).map_err(io::Error::from)?;
            if about.st_mode & 0o222 == 0 {
                return Err(Unsaved::ReadOnly);
            }
            if about.st_nlink > 1 {
                Doubt::OtherNames.unless(agreed)?;
            }
            new.take_after(&old, &about, agreed)?;
        }
        (&new.file).write_all(bytes)?;
        new.file.sync_all()?;
        Ok(new)
    }

    fn take_after(&self, old: &File, about: &Stat, agreed: &[Doubt]) -> Result<(), Unsaved> {
        let new = fstat(&self.file).map_err(io::Error::from)?;
        let mut mode = Mode::from_raw_mode(about.st_mode & 0o7777);
        let mut which = Attributes::All;
        if (new.st_uid, new.st_gid) != (about.st_uid, about.st_gid) {
            let owner = (new.st_uid != about.st_uid).then_some(Uid::from_raw(about.st_uid));
            let group = Some(Gid::from_raw(about.st_gid));
            if fchown(&self.file, owner, group).is_err() {
                Doubt::Owner.unless(agreed)?;
                // What the old group was allowed is not given to another one, and nobody gets a
                // program that runs with the rights of someone else.
                mode &= Mode::from_raw_mode(0o707);
                which = Attributes::Tags;
            }
        }
        fchmod(&self.file, mode).map_err(io::Error::from)?;
        copy_attributes(old, &self.file, which);
        Ok(())
    }

    /// Takes the place of the old file. Gives that, when there was one.
    pub(crate) fn put_in_place(self) -> io::Result<Option<Old>> {
        self.put_by(&[Way::Swap, Way::Link, Way::Move])
    }

    /// The same by the first of `ways` that the file system knows.
    fn put_by(mut self, ways: &[Way]) -> io::Result<Option<Old>> {
        let mut old = None;
        let mut failed = None;
        let mut has_two_names = false;
        for way in ways {
            match self.set_aside(*way) {
                Ok(name) => {
                    old = Some(name);
                    has_two_names = matches!(way, Way::Link);
                }
                // There is none.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                // An access list of macOS keeps it in its place. It could get a second name, which
                // nobody could take away again.
                Err(error) if Errno::from_io_error(&error) == Some(Errno::ACCESS) => {
                    return Err(error);
                }
                Err(error) => {
                    failed = Some(error);
                    continue;
                }
            }
            failed = None;
            break;
        }
        if let Some(error) = failed {
            return Err(immovable(error));
        }
        let (folder, target) = (&self.folder, &self.target);
        // What somebody put there meanwhile is not written over. Only the old one is, while it
        // has another name.
        let put = |name: &OsStr| {
            if has_two_names {
                return Ok(renameat(folder, name, folder, target)?);
            }
            folder.rename_new(name, folder, target)
        };
        // After a swap, the part is in its place, and its name is that of the old one.
        if old.as_ref() != Some(&self.part)
            && let Err(error) = put(&self.part)
        {
            if let Some(old) = &old {
                // Back where it was. With two names, both are of it and stay; one goes then.
                put(old).map_err(|error| stuck(old, &error))?;
                let _ = unlinkat(folder, old, AtFlags::empty());
            }
            return Err(error);
        }
        self.is_waiting = false;
        // So that a power cut does not undo it. The files themselves are whole either way.
        let _ = fsync(&self.folder);
        Ok(old.map(|name| Old {
            folder: Arc::clone(&self.folder),
            at: self.at.clone(),
            name,
            target: self.target.clone(),
            is_to_go: true,
        }))
    }

    /// Gives the old file another name, which it returns. One that is there is left alone: it may
    /// be an old file itself, of a program that had our number and did not get further.
    fn set_aside(&self, way: Way) -> io::Result<OsString> {
        let (folder, part, target) = (&self.folder, &self.part, &self.target);
        for number in 0..NUMBERS {
            let mut aside = part.clone();
            aside.push(format!("-old{number}"));
            let done = match way {
                Way::Swap => {
                    renameat_with(folder, part, folder, target, RenameFlags::EXCHANGE)?;
                    return Ok(part.clone());
                }
                Way::Link => linkat(folder, target, folder, &aside, AtFlags::empty())
                    .map_err(io::Error::from),
                Way::Move => folder.rename_new(target, folder, &aside),
            };
            match done {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                done => return done.map(|()| aside),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

/// How the old file makes room for the new one.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// The two change places in one step.
    Swap,
    /// The old one gets a second name, and then loses the first to the new one.
    Link,
    /// The old one is moved, for a file system that knows neither, such as FAT. For a moment
    /// there is no file of its name.
    Move,
}

impl Drop for Replacement {
    fn drop(&mut self) {
        if self.is_waiting {
            let _ = unlinkat(&self.folder, &self.part, AtFlags::empty());
        }
    }
}

impl Old {
    /// Where it is now.
    pub(crate) fn path(&self) -> PathBuf {
        self.at.join(&self.name)
    }

    /// Puts it where it was, in place of the new one, which goes. When that fails it stays where
    /// it is: somebody else wrote it, and has no other.
    pub(crate) fn put_back(mut self) -> io::Result<()> {
        self.is_to_go = false;
        let (folder, name, target) = (&self.folder, &self.name, &self.target);
        if renameat_with(folder, name, folder, target, RenameFlags::EXCHANGE).is_ok() {
            // The new one has its name now.
            self.is_to_go = true;
            return Ok(());
        }
        renameat(folder, name, folder, target).map_err(|error| stuck(name, &error.into()))
    }
}

/// Why the old file does not make room.
fn immovable(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::ResourceBusy {
        // As with a file that is given to a container.
        let why = "Another file is mounted in its place, so no new one can take it";
        return io::Error::other(why);
    }
    error
}

/// The old file could not go back to its place: its name, which is a hidden one, is said.
fn stuck(name: &OsStr, error: &io::Error) -> io::Error {
    let (name, error) = (name.to_string_lossy(), say::error(error));
    io::Error::other(format!("{error}; the file that was there is now “{name}”"))
}

impl Drop for Old {
    fn drop(&mut self) {
        if self.is_to_go {
            // It is missing when it was taken to the trash.
            let _ = unlinkat(&self.folder, &self.name, AtFlags::empty());
        }
    }
}

/// A new, hidden file.
fn create_beside(folder: &Folder, mode: Mode) -> io::Result<(OsString, File)> {
    let flags = OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    // The name may be as long as names can be already, so it is not made part of the new one.
    for number in 0..NUMBERS {
        let part = OsString::from(format!(".maia-{}-{number}.part", std::process::id()));
        match openat(folder, &part, flags, mode) {
            Ok(file) => return Ok((part, file.into())),
            Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};

    use rustix::fs::{XattrFlags, getxattr, setxattr};

    use super::*;
    use crate::testing::Folder;

    #[test]
    fn a_file_that_is_gone_is_made_as_any_other() {
        let folder = Folder::new();
        let mode = |path: &Path| fs::metadata(path).unwrap().mode() & 0o777;
        let usual = mode(&folder.file("usual", ""));
        let new = Replacement::write(&folder.at("gone"), b"two\n", &[]).unwrap();
        assert!(new.put_in_place().unwrap().is_none());
        assert_eq!(mode(&folder.at("gone")), usual);
    }

    #[test]
    fn what_stands_in_the_way_is_said() {
        let denied = Unsaved::beside(Errno::ACCESS.into());
        assert!(matches!(denied, Unsaved::Folder));
        let full = Unsaved::beside(Errno::NOSPC.into());
        assert!(matches!(full, Unsaved::Failed(_)));
        assert!(
            immovable(Errno::BUSY.into())
                .to_string()
                .contains("mounted")
        );
    }

    /// File systems differ in what they know. By none of the ways may the old file be lost.
    #[test]
    fn the_old_file_is_there_until_it_is_let_go() {
        let folder = Folder::new();
        for way in [Way::Swap, Way::Link, Way::Move] {
            let path = folder.file("a.txt", "one\n");
            let new = || Replacement::write(&path, b"two\n", &[]).unwrap();
            let text = |path: &Path| fs::read_to_string(path).unwrap();
            let old = new().put_by(&[way]).unwrap().expect("the old one");
            assert_eq!(
                (text(&old.path()), text(&path)),
                ("one\n".into(), "two\n".into())
            );
            old.put_back().unwrap();
            assert_eq!(text(&path), "one\n", "{way:?}");
            assert_eq!(folder.names(), ["a.txt"], "{way:?}");
            drop(new().put_by(&[way]).unwrap());
            assert_eq!(text(&path), "two\n");
            fs::remove_file(&path).unwrap();
            assert!(new().put_by(&[way]).unwrap().is_none(), "there was none");
            assert_eq!(folder.names(), ["a.txt"], "{way:?}");
        }
    }

    /// A crash leaves the old file under its hidden name, and process numbers come round again.
    #[test]
    fn an_old_file_that_was_left_is_not_written_over() {
        for way in [Way::Link, Way::Move] {
            let folder = Folder::new();
            let path = folder.file("a.txt", "one\n");
            let new = Replacement::write(&path, b"two\n", &[]).unwrap();
            let left = new.set_aside(way).unwrap();
            // After a second name both are still there.
            let _ = fs::remove_file(&path);
            fs::write(folder.path().join(&left), "the only one\n").unwrap();
            let _ = folder.file("a.txt", "one\n");
            let old = new.put_by(&[way]).unwrap().unwrap();
            let text = |path: &Path| fs::read_to_string(path).unwrap();
            assert_ne!(old.name, left);
            assert_eq!(text(&old.path()), "one\n", "{way:?}");
            assert_eq!(text(&path), "two\n", "{way:?}");
            assert_eq!(
                text(&path.with_file_name(&left)),
                "the only one\n",
                "{way:?}"
            );
        }
    }

    #[test]
    fn permissions_and_tags_go_along() {
        let folder = Folder::new();
        let path = folder.file("run.sh", "echo\n");
        // Only one who may do anything can try this with the file of another user.
        let _ = chown(&path, Some(1234), Some(1235));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o741)).unwrap();
        let has_tags = setxattr(&path, "user.xdg.tags", b"work", XattrFlags::empty()).is_ok();
        let before = fs::metadata(&path).unwrap();
        let new = Replacement::write(&path, b"echo a\n", &[]).unwrap();
        drop(new.put_in_place().unwrap());
        let after = fs::metadata(&path).unwrap();
        assert_eq!(after.mode() & 0o7777, 0o741);
        assert_eq!((after.uid(), after.gid()), (before.uid(), before.gid()));
        if has_tags {
            let mut value = [0_u8; 9];
            assert_eq!(getxattr(&path, "user.xdg.tags", &mut value[..]), Ok(4));
            assert!(value.starts_with(b"work"));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_ban_on_deleting_is_kept_and_leaves_nothing_behind() {
        let folder = Folder::new();
        let path = folder.file("a.txt", "one\n");
        let ask = |tool: &str, words: &[&str]| {
            let tool = maia_base::tool::Tools::system().tool(tool).unwrap();
            let answer = tool.args(words).args([&path]).run().unwrap();
            assert!(answer.ok(), "{}", answer.complaint);
            answer.text()
        };
        let text = || fs::read_to_string(&path).unwrap();
        let new = |bytes| Replacement::write(&path, bytes, &[]).unwrap();

        ask("chmod", &["+a", "nobody deny delete"]);
        drop(new(b"two\n").put_in_place().unwrap());
        assert_eq!(
            (text(), folder.names()),
            ("two\n".into(), vec!["a.txt".into()])
        );
        let list = ask("ls", &["-le"]);
        assert!(list.contains("nobody deny delete"), "{list}");

        ask("chmod", &["+a", "everyone deny delete"]);
        assert!(new(b"three\n").put_in_place().is_err());
        assert_eq!(
            (text(), folder.names()),
            ("two\n".into(), vec!["a.txt".into()])
        );
        let list = ask("ls", &["-le"]);
        assert!(list.contains("everyone deny delete"), "{list}");
        ask("chmod", &["-N"]);
    }

    #[test]
    fn a_large_attribute_goes_along() {
        let folder = Folder::new();
        let path = folder.file("a.txt", "one\n");
        // As large as this disk takes. That of a macOS disk has no limit to speak of.
        let sizes = [200 << 10, 60 << 10, 3 << 10];
        let name = "user.large";
        let fits = |size: &usize| {
            let value = vec![b'x'; *size];
            setxattr(&path, name, &value, XattrFlags::empty()).is_ok()
        };
        let Some(size) = sizes.into_iter().find(fits) else {
            return;
        };
        let new = Replacement::write(&path, b"two\n", &[]).unwrap();
        drop(new.put_in_place().unwrap());
        let mut value = vec![0_u8; size + 1];
        assert_eq!(getxattr(&path, name, &mut value[..]), Ok(size));
    }
}
