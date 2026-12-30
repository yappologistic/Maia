//! Copies, checked byte for byte, with files that make trouble by their name.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::sync::Mutex;
use std::time::Duration;

use maia_testkit::{NO_TEXT, has, link, no_text, pipe};

use super::*;
use crate::fixture::{Disk, Fixture, until};
use crate::job::state::State;

/// A file named so has its first byte changed once it is copied, as a failing drive would.
pub(crate) const SPOILED: &str = "spoiled";
/// One named so cannot be read. Tests run as the administrator read everything else.
pub(crate) const UNREADABLE: &str = "unreadable";
/// One named so takes until the job is cancelled.
pub(crate) const STUCK: &str = "stuck";

/// One named so takes until the original is gone.
pub(crate) const VANISHING: &str = "vanishing";

/// One named so takes until the folder that its copy is made in has the second name.
pub(crate) const FOLLOWING: &str = "following";
#[cfg(unix)]
pub(crate) const ELSEWHERE: &str = "elsewhere";

/// What goes into a folder named so is copied, but never known to be on its disk.
pub(crate) const UNFLUSHED: &str = "unflushed";
/// A folder on a disk that says once that a write failed, as Linux does, and then that all is well.
pub(crate) const UNFLUSHED_ONCE: &str = "unflushed once";

/// A folder on a disk that is there when it is waited for the first time, and not after that.
pub(crate) const UNFLUSHED_LATER: &str = "unflushed later";

/// The numbers of disks that do not take what is written to them.
pub(crate) static PULLED_OUT: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Every file that was copied, and whether its copy was to be on the disk before it counts.
pub(crate) static COPIED: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());

/// Comes between a copy at `to` and whoever made it.
pub(super) fn meddle(state: &State, to: Side<'_>, from: Side<'_>) -> io::Result<()> {
    let is = |what: &str| from.name.as_encoded_bytes().starts_with(what.as_bytes());
    if is(SPOILED) {
        let mut copy = OpenOptions::new().write(true).open(to.full()).unwrap();
        copy.write_all(b"\xff")?;
    } else if is(UNREADABLE) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let there = || what(from).is_ok();
    while is(STUCK) || is(VANISHING) && there() || is(FOLLOWING) && !is_elsewhere(to) {
        state.check()?;
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Whether the folder that is copied into has another name by now.
#[cfg(target_os = "linux")]
fn is_elsewhere(to: Side<'_>) -> bool {
    use std::os::fd::{AsFd, AsRawFd};
    let open = to.folder.as_fd().as_raw_fd();
    let path = std::fs::read_link(format!("/proc/self/fd/{open}")).unwrap();
    path.ends_with(ELSEWHERE)
}

#[cfg(target_os = "macos")]
fn is_elsewhere(to: Side<'_>) -> bool {
    use std::os::fd::AsFd;
    let path = rustix::fs::getpath(to.folder.as_fd()).unwrap();
    path.to_bytes().ends_with(ELSEWHERE.as_bytes())
}

/// It cannot get one while it is open.
#[cfg(windows)]
fn is_elsewhere(_: Side<'_>) -> bool {
    true
}

pub(crate) fn state() -> State {
    State::new(maia_base::Wake::none())
}

pub(crate) fn copy_one(
    f: &Fixture,
    from: &str,
    to: &str,
    purpose: Purpose,
) -> Result<Copied, Failure> {
    let state = state();
    Copier::new(&state, purpose, false, 4).copy(&Piece {
        from: f.place(from),
        what: None,
        to: f.place(to),
        merge: false,
    })
}

#[test]
fn a_link_in_the_way_is_not_written_through() {
    let f = Fixture::new("planted");
    f.write("from.txt", "new");
    f.write("precious.txt", "precious");
    if !link(f.path("precious.txt"), &f.path("to.txt")) {
        return;
    }
    let failure = copy_one(&f, "from.txt", "to.txt", Purpose::Copy).unwrap_err();
    assert_eq!(failure.error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(f.read("precious.txt"), "precious");
    // The link was not ours to take away either.
    assert!(f.path("to.txt").is_symlink());
    // Nor is a folder's name followed when it became a link after it was listed.
    f.write("secret/s.txt", "s");
    assert!(link(f.path("secret"), &f.path("folder")));
    let copied = copy_one(&f, "folder", "copy", Purpose::Copy).unwrap();
    assert_eq!(copied.made.len(), 1);
    assert!(f.path("copy").is_symlink());
}

#[test]
fn a_folder_copied_into_itself_does_not_grow_for_ever() {
    let f = Fixture::new("into-itself");
    f.write("a/deep/x.txt", "x");
    let failure = copy_one(&f, "a", "a/deep/copy", Purpose::Copy).unwrap_err();
    assert_eq!(failure.path, f.path("a/deep/copy"));
    assert_eq!(f.tree(), ["a/", "a/deep/", "a/deep/x.txt: x"]);
}

#[test]
fn a_failed_copy_takes_back_what_it_made_and_nothing_else() {
    let f = Fixture::new("undone");
    for n in 0..40 {
        f.write(&format!("from/deep/{n}.txt"), "x");
    }
    f.write(&format!("from/z/{UNREADABLE}.txt"), "x");
    f.write("beside.txt", "mine");
    let failure = copy_one(&f, "from", "to", Purpose::Copy).unwrap_err();
    assert!(failure.path.ends_with(format!("z/{UNREADABLE}.txt")));
    assert!(!f.path("to").exists());
    assert_eq!(f.read("beside.txt"), "mine");
    // Merged into a folder that was there: only what came goes again.
    f.write("there/deep/old.txt", "old");
    f.write("there/deep/3.txt", "old three");
    let before = tree_of(&f, "there");
    let state = state();
    let merged = Copier::new(&state, Purpose::Copy, false, 4).copy(&Piece {
        from: f.place("from"),
        what: None,
        to: f.place("there"),
        merge: true,
    });
    assert!(merged.is_err());
    assert_eq!(tree_of(&f, "there"), before);
}

fn tree_of(f: &Fixture, name: &str) -> Vec<String> {
    crate::fixture::tree(&f.path(name))
}

#[test]
fn what_is_not_a_file_is_left_out_and_said() {
    let f = Fixture::new("pipe");
    f.write("from/ok.txt", "ok");
    let at = f.path("from/pipe");
    if !pipe(&at) {
        return;
    }
    let state = state();
    let copied = Copier::new(&state, Purpose::Copy, false, 2)
        .copy(&Piece {
            from: f.place("from"),
            what: None,
            to: f.place("to"),
            merge: false,
        })
        .unwrap();
    assert!(copied.partial);
    assert_eq!(tree_of(&f, "to"), ["ok.txt: ok"]);
    let problems = lock(&state.ledger).problems.clone();
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].path == at && problems[0].text.contains("pipe"),
        "{problems:?}"
    );
}

#[test]
fn a_full_disk_leaves_no_half_file() {
    // A disk of one megabyte, where this may be mounted.
    let f = Fixture::new("full");
    let small = f.folder("small");
    let Some(disk) = Disk::small(&small, 1024) else {
        return;
    };
    for n in 0..6 {
        f.write(&format!("from/{n}.bin"), &"x".repeat(300_000));
    }
    f.write("small/there.txt", "there");
    let failure = copy_one(&f, "from", "small/to", Purpose::Copy);
    let left = tree_of(&f, "small");
    // A program that another test starts may hold a file that is gone for a moment longer.
    until("the room to be free again", || disk.free() > 200);
    drop(disk);
    let failure = failure.unwrap_err();
    assert_eq!(
        failure.error.kind(),
        io::ErrorKind::StorageFull,
        "{failure:?}"
    );
    assert_eq!(left, ["there.txt: there"]);
}

#[test]
fn names_that_are_not_text_and_deep_folders_are_copied() {
    let f = Fixture::new("deep");
    // Deeper than a path may be long.
    let mut place = f.place("from");
    let name = &no_text(&"x".repeat(199), "");
    if !has(NO_TEXT, f.takes(name)) {
        return;
    }
    place.folder().new_folder(place.name()).unwrap();
    for _ in 0..30 {
        place = place.enter().unwrap().beside(name);
        place.folder().new_folder(place.name()).unwrap();
    }
    place = place.enter().unwrap().beside("last.txt");
    drop(place.folder().new_file(place.name()).unwrap());
    // Windows takes no folder away that is open to be worked in.
    drop(place);
    copy_one(&f, "from", "to", Purpose::Copy).unwrap();
    let mut place = f.place("to");
    for _ in 0..30 {
        place = place.enter().unwrap().beside(name);
    }
    assert!(place.enter().unwrap().beside("last.txt").look().is_ok());
    drop(place);
    // And gone again, for the end of this test too.
    for name in ["from", "to"] {
        remove::ours(&f.place(name)).unwrap();
    }
}

#[test]
fn a_disk_that_is_waited_for_after_each_file_gets_them_one_by_one() {
    let state = state();
    let threads = |purpose, check, network| {
        let copier = Copier::new(&state, purpose, check, 4);
        copier.settle_each(network).threads
    };
    let waited_for = if can::FLUSH { 4 } else { 1 };
    assert_eq!(threads(Purpose::Move, false, false), waited_for);
    assert_eq!(threads(Purpose::Copy, true, false), waited_for);
    // Nobody waits here, and there one can wait for several at once.
    assert_eq!(threads(Purpose::Copy, false, false), 4);
    assert_eq!(threads(Purpose::Move, false, true), 4);
}
