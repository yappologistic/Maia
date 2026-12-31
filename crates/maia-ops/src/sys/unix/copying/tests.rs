//! What comes along with a copy here: bytes by every way, holes, permissions and attributes.

use maia_testkit::{ADMINISTRATOR, has};
use std::fs::{self, Permissions};
use std::hash::RandomState;
use std::io::{Read, Seek, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::{Duration, SystemTime};

use rustix::fs::{XattrFlags, getxattr, setxattr};

use super::*;
use crate::copy::tests::{copy_one, state};
use crate::copy::{Copier, Piece};
use crate::fixture::Fixture;

#[test]
fn a_disk_without_permissions_is_known_by_every_answer() {
    for error in [Errno::PERM, Errno::NOTSUP, Errno::OPNOTSUPP, Errno::NOSYS] {
        assert!(has_none(error), "{error}");
    }
    assert!(!has_none(Errno::IO) && !has_none(Errno::ROFS));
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
            if !kernel {
                ways.never_in_kernel();
            }
            let state = state();
            let keys = RandomState::new();
            let mut hash = keys.build_hasher();
            let about = About::of(&from).unwrap();
            let hashing = hashed.then_some(&mut hash);
            content::copy(&from, &to, &about, &ways, &state, hashing).unwrap();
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

#[cfg(target_os = "linux")]
#[test]
fn a_file_that_does_not_say_its_length_is_copied() {
    let f = Fixture::new("proc");
    let from = File::open("/proc/self/mountinfo").unwrap();
    let to = File::create(f.path("to")).unwrap();
    let about = About::of(&from).unwrap();
    assert_eq!(about.size, 0);
    content::copy(&from, &to, &about, &Ways::default(), &state(), None).unwrap();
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

/// Whatever was written to it, also a moment ago, and wherever: what the system says of its holes
/// may cost time, but no byte.
#[test]
fn a_copy_has_the_bytes_of_any_file_with_holes() {
    let f = Fixture::new("any-holes");
    maia_testkit::cases(100, |dice| {
        let mut file = File::create(f.path("disk.img")).unwrap();
        for _ in 0..dice.below(6) {
            let at = dice.below(3 << 20) as u64;
            file.seek(io::SeekFrom::Start(at)).unwrap();
            let long = dice.below(100_000);
            file.write_all(&vec![1 + (at % 200) as u8; long]).unwrap();
        }
        file.set_len(dice.below(4 << 20) as u64).unwrap();
        let written = fs::read(f.path("disk.img")).unwrap();
        let from = File::open(f.path("disk.img")).unwrap();
        let about = About::of(&from).unwrap();
        let ways = Ways::default();
        if dice.once_in(2) {
            ways.never_in_kernel();
        }
        let keys = RandomState::new();
        let (mut hash, mut whole) = (keys.build_hasher(), keys.build_hasher());
        whole.write(&written);
        let is_hashed = dice.once_in(2);
        let to = File::create(f.path("to")).unwrap();
        let hashing = is_hashed.then_some(&mut hash);
        content::copy(&from, &to, &about, &ways, &state(), hashing).unwrap();
        assert!(fs::read(f.path("to")).unwrap() == written);
        assert!(!is_hashed || hash.finish() == whole.finish());
    });
}

#[test]
fn what_is_cut_off_a_file_with_holes_does_not_become_zeros() {
    let f = Fixture::new("cut");
    for (hashed, kernel) in [(false, true), (false, false), (true, true)] {
        let mut file = File::create(f.path("disk.img")).unwrap();
        file.seek(io::SeekFrom::Start(4 << 20)).unwrap();
        file.write_all(&vec![7; 1 << 20]).unwrap();
        let from = File::open(f.path("disk.img")).unwrap();
        let about = About::of(&from).unwrap();
        file.set_len(4 << 20 | 5).unwrap();
        let to = File::create(f.path("to")).unwrap();
        let ways = Ways::default();
        if !kernel {
            ways.never_in_kernel();
        }
        let mut hash = RandomState::new().build_hasher();
        let hashing = hashed.then_some(&mut hash);
        let failed = content::copy(&from, &to, &about, &ways, &state(), hashing).unwrap_err();
        assert!(failed.to_string().contains("shorter"), "{failed}");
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

/// Where such labels say what programs may do with a file.
#[cfg(target_os = "linux")]
#[test]
fn a_copy_takes_its_new_places_label_and_a_move_keeps_its_own() {
    let f = Fixture::new("labels");
    let key = f.write("key.pub", "k");
    let name = "security.maia-test";
    let labelled = rustix::fs::lsetxattr(&key, name, b"ssh_home_t", XattrFlags::empty());
    if !has(ADMINISTRATOR, labelled.is_ok()) {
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
    let given = std::os::unix::fs::chown(&tool, someone, someone);
    if !has(ADMINISTRATOR, given.is_ok()) {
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
