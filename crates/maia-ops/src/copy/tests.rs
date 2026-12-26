//! Copies, checked byte for byte, with files that make trouble by their name.

use std::ffi::OsStr;
use std::fs::{self, File, FileTimes, Permissions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::{Duration, SystemTime};

use rustix::fs::{XattrFlags, getxattr, lsetxattr, setxattr};

use super::content::{Came, Ways, copy as copy_content};
use super::*;
use crate::fixture::{Fixture, unmount, until};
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
pub(crate) const ELSEWHERE: &str = "elsewhere";

/// What goes into a folder named so is copied, but never known to be on its disk.
pub(crate) const UNFLUSHED: &str = "unflushed";

pub(super) fn meddle(state: &State, copy: &File, from: Side<'_>) -> io::Result<()> {
    let is = |what: &str| from.name.to_bytes().starts_with(what.as_bytes());
    if is(SPOILED) {
        copy.write_all_at(b"\xff", 0)?;
    } else if is(UNREADABLE) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let there = || what(from).is_ok();
    let is_elsewhere = || {
        let path = fs::read_link(format!("/proc/self/fd/{}", copy.as_raw_fd())).unwrap();
        path.parent().unwrap().ends_with(ELSEWHERE)
    };
    while is(STUCK) || is(VANISHING) && there() || is(FOLLOWING) && !is_elsewhere() {
        state.check()?;
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

fn state() -> State {
    State::new(maia_base::Wake::none())
}

fn copy_one(f: &Fixture, from: &str, to: &str, purpose: Purpose) -> Result<Copied, Failure> {
    let state = state();
    Copier::new(&state, purpose, false, 4).copy(&Piece {
        from: f.place(from),
        what: None,
        to: f.place(to),
        merge: false,
    })
}

#[test]
fn every_way_gives_the_same_bytes() {
    let f = Fixture::new("content");
    let sizes = [0, 1, 4095, 4096, 128 << 10, (128 << 10) + 1, 9 << 20];
    for size in sizes {
        let bytes: Vec<u8> = (0..size).map(|i| (i * 7 % 251) as u8).collect();
        fs::write(f.path("from"), &bytes).unwrap();
        for (hashed, kernel) in [(false, true), (false, false), (true, true)] {
            let from = File::open(f.path("from")).unwrap();
            let to = File::create(f.path("to")).unwrap();
            let ways = Ways::default();
            ways.refuse(true, !kernel);
            let state = state();
            let keys = RandomState::new();
            let mut hash = keys.build_hasher();
            let about = fstat(&from).unwrap();
            let hashing = hashed.then_some(&mut hash);
            let came = copy_content(&from, &to, &about, &ways, &state, hashing).unwrap();
            assert_eq!(came, Came::Written);
            let copied = fs::read(f.path("to")).unwrap();
            assert!(copied == bytes, "{size} {hashed} {kernel}");
            assert_eq!(state.progress().bytes.done, size as u64);
            if hashed {
                let mut whole = keys.build_hasher();
                whole.write(&bytes);
                assert_eq!(hash.finish(), whole.finish(), "{size}");
            }
        }
    }
}

#[test]
fn a_file_that_does_not_say_its_length_is_copied() {
    let f = Fixture::new("proc");
    let from = File::open("/proc/self/mountinfo").unwrap();
    let to = File::create(f.path("to")).unwrap();
    let about = fstat(&from).unwrap();
    assert_eq!(about.st_size, 0);
    copy_content(&from, &to, &about, &Ways::default(), &state(), None).unwrap();
    assert!(f.read("to").contains("/proc"));
}

#[test]
fn holes_stay_holes() {
    let f = Fixture::new("holes");
    let mut file = File::create(f.path("disk.img")).unwrap();
    file.write_all(b"start").unwrap();
    file.seek(io::SeekFrom::Start(40 << 20)).unwrap();
    file.write_all(b"middle").unwrap();
    file.set_len(100 << 20).unwrap();
    drop(file);
    for (check, name) in [(false, "plain"), (true, "checked")] {
        let state = state();
        let copier = Copier::new(&state, Purpose::Copy, check, 1);
        let piece = Piece {
            from: f.place("disk.img"),
            what: None,
            to: f.place(name),
            merge: false,
        };
        copier.copy(&piece).unwrap();
        let about = fs::metadata(f.path(name)).unwrap();
        assert_eq!(about.len(), 100 << 20);
        assert!(about.blocks() * 512 < 1 << 20, "{} blocks", about.blocks());
        let mut copy = File::open(f.path(name)).unwrap();
        copy.seek(io::SeekFrom::Start(40 << 20)).unwrap();
        let mut text = [0; 6];
        copy.read_exact(&mut text).unwrap();
        assert_eq!(&text, b"middle");
        let times = if check { 2 } else { 1 };
        assert_eq!(state.progress().bytes.done, times * (100 << 20));
    }
}

#[test]
fn tags_dates_permissions_and_links_come_along() {
    let f = Fixture::new("attributes");
    let old = SystemTime::UNIX_EPOCH + Duration::new(1_600_000_000, 123_456_789);
    f.write("from/sub/a.txt", "a");
    std::os::unix::fs::symlink("../nowhere", f.path("from/link")).unwrap();
    let tag = |name: &str, value: &str| {
        let empty = XattrFlags::empty();
        setxattr(f.path(name), "user.xdg.tags", value.as_bytes(), empty).unwrap();
    };
    tag("from/sub/a.txt", "red,work");
    tag("from/sub", "blue");
    let mode = |name: &str, mode| {
        fs::set_permissions(f.path(name), Permissions::from_mode(mode)).unwrap();
    };
    mode("from/sub/a.txt", 0o440);
    let times = FileTimes::new().set_modified(old).set_accessed(old);
    for name in ["from/sub/a.txt", "from/sub"] {
        File::open(f.path(name)).unwrap().set_times(times).unwrap();
    }
    // Nothing can be made in it, not even by the copy before it is done.
    mode("from/sub", 0o550);
    copy_one(&f, "from", "to", Purpose::Copy).unwrap();
    for (name, tags, mode) in [("sub/a.txt", "red,work", 0o440), ("sub", "blue", 0o550)] {
        let path = f.path("to").join(name);
        let mut value = [0; 64];
        let length = getxattr(&path, "user.xdg.tags", &mut value[..]).unwrap();
        assert_eq!(&value[..length], tags.as_bytes());
        let about = fs::metadata(&path).unwrap();
        assert_eq!(about.modified().unwrap(), old, "{name}");
        assert_eq!(about.mode() & 0o7777, mode, "{name}");
    }
    assert_eq!(
        fs::read_link(f.path("to/link")).unwrap(),
        Path::new("../nowhere")
    );
    mode("from/sub", 0o750);
}

#[test]
fn a_copy_takes_its_new_places_label_and_a_move_keeps_its_own() {
    let f = Fixture::new("labels");
    let key = f.write("key.pub", "k");
    let name = "security.maia-test";
    if lsetxattr(&key, name, b"ssh_home_t", XattrFlags::empty()).is_err() {
        // Only an administrator can set one.
        return;
    }
    for (purpose, to, kept) in [
        (Purpose::Copy, "copied", false),
        (Purpose::Move, "moved", true),
    ] {
        copy_one(&f, "key.pub", to, purpose).unwrap();
        let label = getxattr(f.path(to), name, &mut [0_u8; 64][..]);
        assert_eq!(label.is_ok(), kept, "{to}");
    }
}

#[test]
fn a_copy_does_not_lend_out_its_makers_rights() {
    let f = Fixture::new("setuid");
    let tool = f.write("tool", "x");
    let someone = Some(12_345);
    if std::os::unix::fs::chown(&tool, someone, someone).is_err() {
        return;
    }
    fs::set_permissions(&tool, Permissions::from_mode(0o6755)).unwrap();
    copy_one(&f, "tool", "copied", Purpose::Copy).unwrap();
    copy_one(&f, "tool", "moved", Purpose::Move).unwrap();
    let copied = fs::metadata(f.path("copied")).unwrap();
    assert_eq!(copied.mode() & 0o7777, 0o755);
    let moved = fs::metadata(f.path("moved")).unwrap();
    assert_eq!((moved.mode() & 0o7777, moved.uid()), (0o6755, 12_345));
}

#[test]
fn a_link_in_the_way_is_not_written_through() {
    let f = Fixture::new("planted");
    f.write("from.txt", "new");
    f.write("precious.txt", "precious");
    std::os::unix::fs::symlink(f.path("precious.txt"), f.path("to.txt")).unwrap();
    let failure = copy_one(&f, "from.txt", "to.txt", Purpose::Copy).unwrap_err();
    assert_eq!(failure.error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(f.read("precious.txt"), "precious");
    // The link was not ours to take away either.
    assert!(f.path("to.txt").is_symlink());
    // Nor is a folder's name followed when it became a link after it was listed.
    f.write("secret/s.txt", "s");
    std::os::unix::fs::symlink(f.path("secret"), f.path("folder")).unwrap();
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
    let pipe = f.path("from/pipe");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &pipe,
        FileType::Fifo,
        Mode::from_raw_mode(0o644),
        0,
    )
    .unwrap();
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
        problems[0].path == pipe && problems[0].text.contains("pipe"),
        "{problems:?}"
    );
}

#[test]
fn a_full_disk_leaves_no_half_file() {
    // A disk of one megabyte, where this may be mounted.
    let f = Fixture::new("full");
    let small = f.folder("small");
    let options = Some(c"size=1m");
    let mounted = rustix::mount::mount(
        "tmpfs",
        &small,
        "tmpfs",
        rustix::mount::MountFlags::empty(),
        options,
    );
    if mounted.is_err() {
        return;
    }
    for n in 0..6 {
        f.write(&format!("from/{n}.bin"), &"x".repeat(300_000));
    }
    f.write("small/there.txt", "there");
    let failure = copy_one(&f, "from", "small/to", Purpose::Copy);
    let left = tree_of(&f, "small");
    // A program that another test starts may hold a file that is gone for a moment longer.
    until("the room to be free again", || {
        rustix::fs::statvfs(&small).unwrap().f_bavail > 200
    });
    unmount(&small);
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
    let name = OsStr::from_bytes(&[0xe9; 200]);
    mkdirat(place.folder(), place.name(), Mode::from_raw_mode(0o755)).unwrap();
    for _ in 0..30 {
        place = place.enter().unwrap().beside(name);
        mkdirat(place.folder(), place.name(), Mode::from_raw_mode(0o755)).unwrap();
    }
    let place = place.enter().unwrap().beside("last.txt");
    let flags = OFlags::CREATE | OFlags::WRONLY;
    openat(
        place.folder(),
        place.name(),
        flags,
        Mode::from_raw_mode(0o644),
    )
    .unwrap();
    copy_one(&f, "from", "to", Purpose::Copy).unwrap();
    let mut place = f.place("to");
    for _ in 0..30 {
        place = place.enter().unwrap().beside(name);
    }
    assert!(place.enter().unwrap().beside("last.txt").stat().is_ok());
    // And gone again, for the end of this test too.
    for name in ["from", "to"] {
        remove::ours(&f.place(name)).unwrap();
    }
}
