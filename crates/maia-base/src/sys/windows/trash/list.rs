//! The second names that are there at this moment, written down before they are made. When the
//! program ends too early, or somebody has a second name itself open so that it cannot go, as a
//! virus scanner may for a moment, the next time something is thrown away the list tells which are
//! left.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use super::super::wide;
use super::net;
use crate::files::private_folder;
use crate::{names, paths};

/// One is a few paths long.
const LARGEST: u64 = 16 << 20;

/// A list that is there until this goes, and longer when a name on it is. Nobody else can open it
/// meanwhile, which tells it from one that was left.
#[derive(Debug)]
pub(super) struct List {
    file: Option<File>,
    path: PathBuf,
    names: Vec<PathBuf>,
}

impl List {
    /// Writes down the second names of what is at `paths`. Those that were left before are settled
    /// first: a file whose second name is still there could not get one again.
    pub(super) fn of<'a>(paths: impl Iterator<Item = &'a Path>) -> io::Result<Self> {
        Self::after(&paths::state_dir().join("kept"), paths)
    }

    fn after<'a>(folder: &Path, paths: impl Iterator<Item = &'a Path>) -> io::Result<Self> {
        settle_left(folder);
        Self::within(folder, paths)
    }

    fn within<'a>(folder: &Path, paths: impl Iterator<Item = &'a Path>) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        private_folder(folder)?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("{}-{number}", std::process::id()));
        let names: Vec<PathBuf> = paths.filter_map(net::second_of).collect();
        let mut lines = Vec::new();
        for second in &names {
            lines.extend_from_slice(second.as_os_str().as_encoded_bytes());
            lines.push(b'\n');
        }
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true).share_mode(0);
        let mut list = Self {
            file: Some(options.open(&path)?),
            path,
            names,
        };
        if let Some(file) = &mut list.file {
            file.write_all(&lines)?;
        }
        Ok(list)
    }
}

impl Drop for List {
    fn drop(&mut self) {
        drop(self.file.take());
        let is_left =
            |name: &PathBuf| wide::whole(name).is_ok_and(|name| fs::symlink_metadata(name).is_ok());
        if !self.names.iter().any(is_left) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Settles what the lists in `folder` name, and takes them away.
fn settle_left(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        // Another one that is running has its own open.
        let Ok(file) = File::open(entry.path()) else {
            continue;
        };
        let mut lines = Vec::new();
        if file.take(LARGEST).read_to_end(&mut lines).is_err() {
            continue;
        }
        // What cannot be settled now, as something new has its name or it is in use, is tried again.
        let is_settled = |path: &[u8]| {
            let path = names::from_bytes(path.to_vec());
            match net::settle_left(Path::new(&path)) {
                Ok(()) => true,
                Err(error) => error.kind() == io::ErrorKind::NotFound,
            }
        };
        let paths = lines.split(|&byte| byte == b'\n');
        let paths = paths.filter(|path| !path.is_empty());
        if paths.filter(|path| !is_settled(path)).count() == 0 {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::net::Net;
    use super::*;

    #[test]
    fn a_list_that_was_left_is_settled_and_one_in_use_is_not() {
        let folder = std::env::temp_dir().join(format!("maia-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let (lists, path) = (folder.join("lists"), folder.join("a.txt"));
        fs::write(&path, "a").unwrap();
        let second = net::second_of(&path).unwrap();
        fs::hard_link(&path, &second).unwrap();
        let count = || fs::read_dir(&lists).unwrap().count();

        let list = List::within(&lists, [path.as_path()].into_iter()).unwrap();
        settle_left(&lists);
        assert!(second.exists());
        fs::remove_file(&second).unwrap();
        let at = list.path.clone();
        drop(list);
        assert_eq!(count(), 0);

        fs::hard_link(&path, &second).unwrap();
        fs::write(&at, second.as_os_str().as_encoded_bytes()).unwrap();
        settle_left(&lists);
        assert!(!second.exists() && path.exists());
        assert_eq!(count(), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    /// Whoever has a file open can keep the name that he opened it by from being taken away. The
    /// other names of it can go.
    #[test]
    fn a_second_name_that_cannot_go_yet_is_not_forgotten() {
        let folder = std::env::temp_dir().join(format!("maia-stuck-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let (lists, path) = (folder.join("lists"), folder.join("a.txt"));
        fs::write(&path, "a").unwrap();
        let second = net::second_of(&path).unwrap();
        let count = || fs::read_dir(&lists).unwrap().count();

        let list = List::within(&lists, [path.as_path()].into_iter()).unwrap();
        let net = Net::below(&path).unwrap();
        // For others to read and write, and not to delete.
        let used = OpenOptions::new().read(true).share_mode(3).open(&second);
        let used = used.unwrap();
        net.settle(None).unwrap();
        assert!(second.exists());
        drop(list);
        assert_eq!(count(), 1);

        drop(used);
        let list = List::after(&lists, [path.as_path()].into_iter()).unwrap();
        assert!(!second.exists() && path.exists());
        drop(list);
        assert_eq!(count(), 0);
        fs::remove_dir_all(folder).unwrap();
    }
}
