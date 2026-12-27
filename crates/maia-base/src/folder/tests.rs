use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;

/// A folder of its own for a test, which goes with it.
struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Self {
        let at = format!("maia-folder-{}-{name}", std::process::id());
        let at = std::env::temp_dir().join(at);
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        // Written so that what is in it may have a long path on every system.
        Self(at.canonicalize().unwrap())
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn os(name: &str) -> &OsStr {
    OsStr::new(name)
}

#[test]
fn a_folder_tells_its_names_and_what_they_are() {
    let room = Room::new("names");
    // More than one handing over of names has room for.
    let long = "x".repeat(200);
    for n in 0..500 {
        fs::write(room.0.join(format!("{long}{n}")), "").unwrap();
    }
    fs::create_dir(room.0.join("in\u{e9}\u{1f30a}")).unwrap();
    fs::write(room.0.join(".hidden"), "four").unwrap();
    let mut names = Names::default();
    names
        .read(&Folder::open(&std::env::temp_dir(), true).unwrap())
        .unwrap();
    let folder = Folder::open(&room.0, true).unwrap();
    names.read(&folder).unwrap();
    assert_eq!(names.len(), 502);
    let at = |name: &str| (0..names.len()).find(|&at| names.name(at) == name.as_bytes());
    let hidden = at(".hidden").unwrap();
    assert_eq!(names.hidden(hidden), crate::can::DOTS_HIDE);
    assert_eq!(names.what(hidden), Kind::File);
    assert_eq!(names.look(&folder, hidden).unwrap().size, 4);
    let inner = at("in\u{e9}\u{1f30a}").unwrap();
    assert_eq!(names.what(inner), Kind::Folder);
    assert_eq!(names.os(inner), os("in\u{e9}\u{1f30a}"));
    assert!(names.has(b".hidden") && !names.has(b"hidden"));
    assert_eq!(
        (names.name(502), names.what(502)),
        (&b""[..], Kind::Unknown)
    );
}

#[cfg(windows)]
#[test]
fn a_mark_hides_a_file() {
    use std::os::windows::fs::OpenOptionsExt;
    const HIDDEN: u32 = 2;
    const SYSTEM: u32 = 4;
    let room = Room::new("mark");
    let mut options = File::options();
    options.write(true).create_new(true);
    for (name, mark) in [
        ("plain", 0),
        ("secret", HIDDEN),
        ("system", HIDDEN | SYSTEM),
    ] {
        options.attributes(mark).open(room.0.join(name)).unwrap();
    }
    let folder = Folder::open(&room.0, true).unwrap();
    let mut names = Names::default();
    names.read(&folder).unwrap();
    for at in 0..names.len() {
        let name = names.name(at);
        assert_eq!(names.hidden(at), name != b"plain");
        assert_eq!(
            names.look(&folder, at).unwrap().is_system,
            name == b"system"
        );
        let looked = folder.look(names.os(at)).unwrap();
        assert_eq!(looked.is_hidden, names.hidden(at));
    }
}

#[test]
fn a_look_says_what_a_file_is() {
    let room = Room::new("look");
    let folder = Folder::hold(&room.0).unwrap();
    let mut file = folder.new_file(os("a")).unwrap();
    file.write_all(b"words").unwrap();
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    file.set_modified(modified).unwrap();
    drop(file);
    assert!(folder.new_file(os("a")).is_err());
    let about = folder.look(os("a")).unwrap();
    assert_eq!((about.kind, about.size, about.links), (Kind::File, 5, 1));
    assert_eq!(about.modified, modified);
    assert!(about.changed > modified && !about.is_folder() && !about.is_away);
    assert_eq!(folder.size(os("a")).unwrap(), (5, Kind::File));
    let mut open = folder.file(os("a")).unwrap();
    assert_eq!(About::of(&open).unwrap().id, about.id);
    let mut text = String::new();
    open.read_to_string(&mut text).unwrap();
    assert_eq!(text, "words");
    fs::hard_link(room.0.join("a"), room.0.join("b")).unwrap();
    let other = folder.look(os("b")).unwrap();
    assert_eq!((other.id, other.links), (about.id, 2));
    assert_ne!(folder.id().unwrap(), about.id);
    assert_eq!(folder.id().unwrap(), folder.about().unwrap().id);
    let none = folder.look(os("none")).unwrap_err();
    assert_eq!(none.kind(), io::ErrorKind::NotFound);
}

#[test]
fn things_are_made_moved_and_taken_away_by_name() {
    let room = Room::new("change");
    let folder = Folder::hold(&room.0).unwrap();
    folder.new_folder(os("in")).unwrap();
    let inside = folder.enter(os("in")).unwrap();
    drop(folder.new_file(os("a")).unwrap());
    folder.rename_new(os("a"), &inside, os("b")).unwrap();
    drop(folder.new_file(os("b")).unwrap());
    let taken = folder.rename_new(os("b"), &inside, os("b")).unwrap_err();
    assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
    assert!(folder.remove_file(os("in")).is_err());
    assert!(folder.remove_folder(os("b")).is_err());
    inside.unlock().unwrap();
    inside.remove_file(os("b")).unwrap();
    drop(inside);
    folder.remove_folder(os("in")).unwrap();
    let path = room.0.join("b");
    let mut rights = fs::metadata(&path).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(&path, rights).unwrap();
    // Whoever may change the folder may take a file away that is read only.
    folder.remove_file(os("b")).unwrap();
    assert!(folder.about().unwrap().is_folder());
    let mut names = Names::default();
    names.read(&folder).unwrap();
    assert!(names.is_empty());
}

#[test]
fn a_name_can_change_its_case_alone() {
    let room = Room::new("case");
    let folder = Folder::hold(&room.0).unwrap();
    drop(folder.new_file(os("b")).unwrap());
    // Some disks take the two for one name.
    folder.rename_new(os("b"), &folder, os("B")).unwrap();
    let mut names = Names::default();
    names.read(&folder).unwrap();
    assert_eq!((names.len(), names.name(0)), (1, &b"B"[..]));
}

#[test]
fn a_folder_in_use_stays_the_same_one() {
    let room = Room::new("hold");
    fs::create_dir_all(room.0.join("a/b")).unwrap();
    let folder = Folder::hold(&room.0.join("a/b")).unwrap();
    // Either it cannot be moved away, or what is done goes on in the one that was opened.
    let moved = fs::rename(room.0.join("a"), room.0.join("c")).is_ok();
    drop(folder.new_file(os("x")).unwrap());
    let at = if moved { "c/b/x" } else { "a/b/x" };
    assert!(room.0.join(at).exists());
}

#[test]
fn two_changes_in_one_moment_are_told_apart_after_a_while() {
    let room = Room::new("moment");
    let folder = Folder::hold(&room.0).unwrap();
    for _ in 0..5 {
        let begun = Instant::now();
        fs::write(room.0.join("a"), "one").unwrap();
        let new = folder.look(os("a")).unwrap();
        let unsure = new.unsure_for();
        // On a busy computer it can be looked at late.
        let is_late = begun.elapsed() > STEP / 2;
        assert!(is_late || !unsure.is_zero(), "it was written just now");
        std::thread::sleep(unsure);
        let settled = folder.look(os("a")).unwrap();
        assert!(settled.unsure_for().is_zero());
        fs::write(room.0.join("a"), "two").unwrap();
        assert_ne!(folder.look(os("a")).unwrap().changed, settled.changed);
    }
}

#[test]
fn nobody_writes_to_a_file_that_is_held_where_that_can_be() {
    let room = Room::new("rest");
    let folder = Folder::hold(&room.0).unwrap();
    let path = room.0.join("a");
    fs::write(&path, "words").unwrap();
    let writes = || File::options().write(true).open(&path);
    let (about, held) = folder.look_and_hold(os("a")).unwrap();
    assert_eq!((about.kind, about.size), (Kind::File, 5));
    assert_eq!(writes().is_err(), cfg!(windows));
    assert!(folder.file_at_rest(os("a")).is_ok(), "reading is no harm");
    // It can still go while it is held, and whoever writes to it first is not disturbed.
    drop(held);
    let writer = writes().unwrap();
    assert_eq!(folder.look_and_hold(os("a")).is_err(), cfg!(windows));
    assert_eq!(folder.file_at_rest(os("a")).is_err(), cfg!(windows));
    drop(writer);
    let held = folder.look_and_hold(os("a")).unwrap();
    folder.remove_file(os("a")).unwrap();
    drop(held);
    assert!(!path.exists());
    fs::create_dir(room.0.join("b")).unwrap();
    let (about, held) = folder.look_and_hold(os("b")).unwrap();
    assert!(about.is_folder() && held.is_none());
}

/// Makes `at` lead to the folder `to`, in the way that anybody may on this system.
fn lead(at: &Path, to: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    crate::sys::links::lead(at, to).unwrap();
}

#[test]
fn a_link_is_itself_and_not_what_it_leads_to() {
    let room = Room::new("link");
    fs::create_dir(room.0.join("far")).unwrap();
    fs::write(room.0.join("far/kept"), "kept").unwrap();
    lead(&room.0.join("link"), &room.0.join("far"));
    let folder = Folder::hold(&room.0).unwrap();
    folder.copy_link(os("link"), &folder, os("copy")).unwrap();
    for name in ["link", "copy"] {
        assert_eq!(folder.look(os(name)).unwrap().kind, Kind::Link);
        assert!(folder.enter(os(name)).is_err() && folder.file(os(name)).is_err());
        assert!(Folder::open(&room.0.join(name), false).is_err());
        let followed = Folder::open(&room.0.join(name), true).unwrap();
        let far = folder.enter(os("far")).unwrap();
        assert_eq!(followed.id().unwrap(), far.id().unwrap());
    }
    let mut names = Names::default();
    names.read(&folder).unwrap();
    let links = (0..names.len()).filter(|&at| names.what(at) == Kind::Link);
    assert_eq!((links.count(), names.len()), (2, 3));
    folder.remove_file(os("link")).unwrap();
    folder.remove_file(os("copy")).unwrap();
    assert!(room.0.join("far/kept").exists());
}

#[test]
fn what_is_no_folder_is_not_opened_as_one() {
    let room = Room::new("none");
    fs::write(room.0.join("file"), "").unwrap();
    for name in ["file", "none"] {
        assert!(Folder::open(&room.0.join(name), true).is_err());
        assert!(Folder::hold(&room.0).unwrap().enter(os(name)).is_err());
    }
}

#[test]
fn the_disk_of_the_tests_is_here() {
    let folder = Folder::open(&std::env::temp_dir(), true).unwrap();
    assert_eq!(folder.medium().unwrap(), Medium::Local);
    assert_eq!(Medium::of(&std::env::temp_dir()).unwrap(), Medium::Local);
    assert!(!folder.is_away());
}

#[test]
fn a_file_is_known_by_every_name_it_has() {
    let room = Room::new("other-names");
    let [one, two, other] = ["one", "two", "other"].map(|name| room.0.join(name));
    fs::write(&one, "same").unwrap();
    fs::write(&other, "same").unwrap();
    let about = |path: &Path| About::of(&File::open(path).unwrap()).unwrap();
    assert_eq!(about(&one).links, 1);
    fs::hard_link(&one, &two).unwrap();
    assert_eq!((about(&one).links, about(&other).links), (2, 1));
    assert_eq!(about(&one).id, about(&two).id);
    assert_ne!(about(&one).id, about(&other).id);
    assert_eq!(Id::of(&File::open(&one).unwrap()).unwrap(), about(&two).id);
}

#[test]
fn a_new_link_leads_where_it_was_told() {
    let room = Room::new("new-link");
    fs::create_dir(room.0.join("far")).unwrap();
    fs::write(room.0.join("far/in"), "in").unwrap();
    let folder = Folder::hold(&room.0).unwrap();
    folder.new_link(os("link"), &room.0.join("far")).unwrap();
    assert_eq!(folder.look(os("link")).unwrap().kind, Kind::Link);
    assert_eq!(fs::read(room.0.join("link/in")).unwrap(), b"in");
}

#[test]
fn what_nobody_can_do_without_is_known() {
    let of = |path: &Path| Folder::open(path, true).unwrap().id().unwrap();
    assert!(of(&paths::home()).is_needed());
    let top = std::env::temp_dir();
    assert!(of(top.ancestors().last().unwrap()).is_needed());
    let room = Room::new("needed");
    assert!(!of(&room.0).is_needed());
}
