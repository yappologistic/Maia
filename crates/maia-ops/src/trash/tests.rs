use std::fs;
use std::time::{Duration, SystemTime};

use maia_base::time;
use maia_testkit::link;

use super::went::Went;
use super::*;
use crate::fixture::{Fixture, read};

/// The top of a disk where this person can make no folder, and of one that is full.
pub(crate) const FULL: &str = "full";

/// What the disk at `top` says when a trash is made on it.
pub(crate) fn refuse(top: &Path) -> io::Result<()> {
    match top.file_name().and_then(std::ffi::OsStr::to_str) {
        Some(FULL) => Err(io::ErrorKind::StorageFull.into()),
        _ => Ok(()),
    }
}

#[test]
fn thrown_away_listed_restored_and_deleted() {
    let f = Fixture::new("trash");
    let path = f.write("doomed file.txt", "bye");
    let item = f.trash.put(&path).unwrap();
    assert!(!path.exists());
    assert_eq!(f.trash.list(), std::slice::from_ref(&item));
    assert_eq!(item.original, path);
    assert!((time::now() - item.deleted.unwrap()).abs() < 5);
    f.trash.restore(&item).unwrap();
    assert_eq!(f.read("doomed file.txt"), "bye");
    assert_eq!(f.trash.list(), []);
    let item = f.trash.put(&path).unwrap();
    // Something else has its place now, and its folder may be gone.
    f.write("doomed file.txt", "new");
    let refused = f.trash.restore(&item).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
    f.trash.restore_as(&item, &f.path("a/b/c.txt")).unwrap();
    assert_eq!(
        (f.read("a/b/c.txt"), f.read("doomed file.txt")),
        ("bye".into(), "new".into())
    );
    let item = f.trash.put(&path).unwrap();
    f.trash.purge(&item).unwrap();
    assert!(!item.file.exists() && f.trash.list().is_empty());
}

/// A list that is looked at for a while may be old: by then something else can lie in the trash
/// under the name that is remembered.
#[test]
fn a_newer_thing_of_the_same_name_is_not_taken_for_the_one_that_was_listed() {
    let f = Fixture::new("stale");
    let item = f.trash.put(&f.write("a.txt", "newer")).unwrap();
    assert_eq!(f.trash.list(), std::slice::from_ref(&item));
    let stale = Item {
        deleted: item.deleted.map(|at| at - 60),
        ..item.clone()
    };
    for refused in [f.trash.purge(&stale), f.trash.restore(&stale)] {
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::NotFound);
    }
    assert_eq!(read(&item.file), "newer");
    f.trash.restore(&item).unwrap();
}

#[test]
fn one_name_thrown_away_often_keeps_every_version() {
    let f = Fixture::new("versions");
    let path = f.path("notes.txt");
    let mut moments = Vec::new();
    for n in 0..40 {
        f.write("notes.txt", &n.to_string());
        f.trash.put(&path).unwrap();
        std::thread::sleep(Duration::from_millis(8));
        moments.push(SystemTime::now());
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(f.trash.list().len(), 40);
    let mut index = f.trash.index();
    assert!(index.has(&path));
    // The one a change threw away, though newer ones went since.
    let version = index.take_newest(&path, Some(moments[7])).unwrap();
    assert_eq!(read(&version.file), "7");
    let version = index.take_newest(&path, Some(moments[7])).unwrap();
    assert_eq!(read(&version.file), "6", "each is taken once");
    assert_eq!(read(&index.take_newest(&path, None).unwrap().file), "39");
}

#[test]
fn what_a_newer_file_took_the_place_of_goes_back_to_its_own_name() {
    let f = Fixture::new("replaced");
    let path = f.write("notes.txt", "new");
    let aside = f.write(".notes.txt.old", "old");
    let item = f.trash.put_named(&aside, &path).unwrap();
    assert_eq!(item.original, path);
    assert!(!aside.exists());
    assert_eq!(f.read("notes.txt"), "new", "the newer one stays");
    fs::remove_file(&path).unwrap();
    f.trash.restore(&item).unwrap();
    assert_eq!(f.read("notes.txt"), "old");
}

#[test]
fn a_link_goes_itself_and_names_of_any_kind_fit() {
    let f = Fixture::new("names");
    let kept = f.write("kept.txt", "kept");
    if !link(&kept, &f.path("link")) {
        return;
    }
    let item = f.trash.put(&f.path("link")).unwrap();
    assert!(kept.exists() && item.file.is_symlink());
    let long = f.root().join("e".repeat(255));
    for text in ["one", "two"] {
        fs::write(&long, text).unwrap();
        f.trash.put(&long).unwrap();
    }
    let items = f.trash.list();
    assert_eq!(items.iter().filter(|item| item.original == long).count(), 2);
}

#[test]
fn what_gets_the_name_in_the_trash_of_what_left_it_keeps_the_time_it_went() {
    let f = Fixture::new("same-name");
    let item = |file: PathBuf| Item {
        file,
        original: f.path("a"),
        deleted: Some(1),
    };
    let went = Went::default();
    // As on macOS: the two change places, and what comes has the name there of what goes.
    let old = item(f.write("in the trash", "old"));
    went.note(&old);
    let times = went.times(&old).unwrap();
    let back = f.path("a");
    fs::rename(&old.file, &back).unwrap();
    let new = item(f.write("in the trash", "new"));
    went.note(&new);
    went.left(&old, times, &back);
    assert_eq!(went.times(&new).map(|times| times.len()), Some(1));
    // And what left takes its times along when it goes again.
    fs::remove_file(&new.file).unwrap();
    fs::rename(&back, &old.file).unwrap();
    went.note(&old);
    assert_eq!(went.times(&old).map(|times| times.len()), Some(2));
}
