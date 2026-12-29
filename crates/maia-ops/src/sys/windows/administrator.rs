//! The file operation of the system, which asks the person itself and does the one thing for them.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::files::mounted_within;
use maia_base::meant::Meant;
use maia_base::own::administrator::{Deed, carry_out as do_it, is_there};
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::administrator::Errand;

/// What is said of things that are copied.
pub(crate) const COPIED: &str =
    "What is there under the same name stays, and the new one gets another name.";
/// The same of those that are moved.
pub(crate) const MOVED: &str = COPIED;

/// Whether it can be offered: not where the system asks nobody, or Maia has the rights already.
pub(crate) fn available(_tools: &Tools) -> bool {
    is_there()
}

pub(crate) fn carry_out(errand: &Errand, _tools: &Tools, cancel: &Cancel) -> io::Result<()> {
    let going: Vec<PathBuf> = match errand {
        Errand::Delete(things) => things.iter().map(Meant::path).map(Into::into).collect(),
        Errand::Move(paths, _) => paths.clone(),
        _ => Vec::new(),
    };
    if let Some(disk) = going.iter().find_map(|path| mounted_within(path)) {
        let text = format!("“{}” is a disk that is mounted there", disk.display());
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, text));
    }
    // The system would give it another name, and that is not what was asked for.
    if let Errand::Rename(_, to) | Errand::NewFile(to) | Errand::NewFolder(to) = errand
        && to.symlink_metadata().is_ok()
        && !matches!(errand, Errand::Rename(from, _) if is_same(from, to))
    {
        let name = to.file_name().unwrap_or_default().display();
        let text = format!("“{name}” is already there");
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, text));
    }
    let deed = match errand {
        Errand::Copy(paths, folder) => Deed::Copy(paths, folder),
        Errand::Move(paths, folder) => Deed::Move(paths, folder),
        Errand::Delete(_) => Deed::Delete(&going),
        Errand::NewFolder(path) => Deed::NewFolder(path),
        Errand::NewFile(path) => Deed::NewFile(path),
        Errand::Rename(from, to) => Deed::Rename(from, to),
        // Who may do what is said in the system's own dialog, which asks by itself.
        Errand::Permissions { .. } => return Err(io::ErrorKind::Unsupported.into()),
    };
    let errand = errand.clone();
    let check = move |one: Option<&Path>| match (one, &errand) {
        (Some(path), Errand::Delete(things)) => {
            let mut same = things.iter().filter(|thing| thing.path() == path);
            same.try_for_each(Meant::check)
        }
        _ => errand.check(),
    };
    do_it(deed, Arc::new(check), cancel)
}

/// Whether two names are one file, as when only capitals change. A link that would get the name of
/// what it leads to is not.
fn is_same(one: &Path, other: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    one.parent() == other.parent()
        && name(one) == name(other)
        && real(one).is_some_and(|it| Some(it) == real(other))
}

#[cfg(test)]
mod tests {
    use maia_testkit::TempFolder;

    use super::*;

    #[test]
    fn what_the_computer_needs_and_what_is_another_now_are_left_alone() {
        let folder = TempFolder::new();
        let run = |errand: Errand| errand.run(&Tools::default(), &Cancel::new()).unwrap_err();
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        for errand in [
            Errand::Delete(vec![Meant::unseen(windows.clone()).again()]),
            Errand::Move(vec![windows.clone()], folder.path().into()),
            Errand::Rename(windows.clone(), windows.with_file_name("Other")),
        ] {
            let error = run(errand);
            assert!(error.to_string().contains("can't do without it"), "{error}");
        }
        assert!(windows.is_dir());
        let file = folder.path().join("a.txt");
        std::fs::write(&file, "seen").unwrap();
        let errand = Errand::Delete(vec![Meant::unseen(file.clone())]).as_seen_now();
        std::fs::remove_file(&file).unwrap();
        std::fs::write(&file, "another, and longer").unwrap();
        run(errand);
        assert!(file.exists());
        let other = folder.path().join("b.txt");
        std::fs::write(&other, "b").unwrap();
        for errand in [
            Errand::Rename(other.clone(), file.clone()),
            Errand::NewFile(file.clone()),
            Errand::NewFolder(file),
        ] {
            assert_eq!(run(errand).kind(), io::ErrorKind::AlreadyExists);
        }
        assert!(other.exists());
    }
}
