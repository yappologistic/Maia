use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::Duration;

use super::*;
use crate::Transfer;
use crate::fixture::{Fixture, read, write};
use crate::job::{Conflict, Task};
use crate::undo::Stack;

/// The top of a disk where this person can make no folder, and of one that is full.
pub(crate) const FORBIDDEN: &str = "forbidden";
pub(crate) const FULL: &str = "full";

/// What the disk at `top` says when a trash is made on it.
pub(super) fn refuse(top: &Path) -> io::Result<()> {
    match top.file_name().and_then(OsStr::to_str) {
        Some(FORBIDDEN) => Err(rustix::io::Errno::ACCESS.into()),
        Some(FULL) => Err(rustix::io::Errno::NOSPC.into()),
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
    assert!(!item.info.exists() && f.trash.list().is_empty());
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
    assert!(!item.file.exists() && !item.info.exists());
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
    symlink(&kept, f.path("link")).unwrap();
    let item = f.trash.put(&f.path("link")).unwrap();
    assert!(kept.exists() && item.file.is_symlink());
    let long = f.root().join(OsStr::from_bytes(&[0xe9; 255]));
    for text in ["one", "two"] {
        fs::write(&long, text).unwrap();
        f.trash.put(&long).unwrap();
    }
    let items = f.trash.list();
    assert_eq!(items.iter().filter(|item| item.original == long).count(), 2);
}

#[test]
fn another_disk_has_its_own_with_paths_from_its_top() {
    let f = Fixture::new("top");
    let Some(far) = &f.far else { return };
    fs::create_dir(far.join("deep")).unwrap();
    let path = far.join("deep/film.mkv");
    fs::write(&path, "film").unwrap();
    let item = f.trash.put(&path).unwrap();
    let user = rustix::process::getuid().as_raw();
    assert!(
        item.file
            .starts_with(far.join(format!(".Trash-{user}/files")))
    );
    assert!(read(&item.info).contains("Path=deep/film.mkv\n"));
    assert_eq!(f.trash.list(), std::slice::from_ref(&item));
    f.trash.restore(&item).unwrap();
    assert_eq!(read(&path), "film");
    // One set up for all, which counts only when nobody can take from it what is not theirs.
    let shared = far.join(".Trash");
    fs::create_dir(&shared).unwrap();
    f.trash.put(&path).unwrap();
    assert!(!shared.join(user.to_string()).exists());
    fs::write(&path, "film").unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
    let fresh = Trash::at(&f.path("home"), std::slice::from_ref(far));
    let item = fresh.put(&path).unwrap();
    assert!(item.file.starts_with(shared.join(user.to_string())));
    assert_eq!(fresh.list().len(), 2);
}

#[test]
fn a_trash_that_is_a_link_is_not_trusted() {
    let f = Fixture::new("planted");
    let Some(far) = &f.far else { return };
    let user = rustix::process::getuid().as_raw();
    symlink(f.folder("theirs"), far.join(format!(".Trash-{user}"))).unwrap();
    let path = far.join("secret");
    fs::write(&path, "secret").unwrap();
    let error = f.trash.put(&path).unwrap_err();
    // That there can be no trash would let what is replaced be deleted.
    assert_ne!(error.kind(), io::ErrorKind::Unsupported);
    assert!(path.exists());
}

#[test]
fn emptied_by_age_what_has_no_date_stays() {
    let f = Fixture::new("age");
    let trash = Trash::at(&f.path("Trash"), &[]);
    for (name, date) in [
        ("old", "2026-08-01T10:00:00"),
        ("new", "2026-10-15T10:00:00"),
        ("undated", "not a date"),
    ] {
        f.write(&format!("Trash/files/{name}/inside.txt"), "x");
        let text = format!("[Trash Info]\nPath=/somewhere/{name}\nDeletionDate={date}\n");
        f.write(&format!("Trash/info/{name}.trashinfo"), &text);
    }
    let cutoff = time::from_local(2026, 9, 16, 0, 0, 0).unwrap();
    assert_eq!(trash.empty_older(cutoff), 1);
    let mut left: Vec<_> = trash.list().into_iter().map(|item| item.original).collect();
    left.sort();
    assert_eq!(
        left,
        ["/somewhere/new", "/somewhere/undated"].map(PathBuf::from)
    );
    assert!(!f.path("Trash/files/old").exists());
    assert!(f.path("Trash/files/undated/inside.txt").exists());
}

#[test]
fn a_trash_is_known_by_its_place() {
    let f = Fixture::new("known");
    f.trash.put(&f.write("a", "a")).unwrap();
    let home = f.trash.folders().remove(0);
    assert!(f.trash.is_files_folder(&home.join("files")));
    assert!(!f.trash.is_files_folder(&home.join("info")));
    f.write("mine/files/x", "x");
    f.write("mine/info/x", "x");
    assert!(!f.trash.is_files_folder(&f.path("mine/files")));
}

/// The trash a stranger could put on a disk: what is in it is said to be in `files`, a link.
fn planted(f: &Fixture, far: &Path, link: &str) -> PathBuf {
    let bin = far.join(format!(".Trash-{}", rustix::process::getuid().as_raw()));
    let text = "[Trash Info]\nPath=x\nDeletionDate=2020-01-01T00:00:00\n";
    f.write("home/Documents/thesis.txt", "precious");
    let real = if link == "bin" {
        let real = f.folder("home/planted");
        symlink(&real, &bin).unwrap();
        real
    } else {
        fs::create_dir(&bin).unwrap();
        bin.clone()
    };
    if link == "info" {
        write(&f.path("home/Documents.trashinfo"), text);
        symlink(f.path("home"), real.join("info")).unwrap();
        write(&real.join("files/Documents"), "x");
    } else {
        write(&real.join("info/Documents.trashinfo"), text);
        symlink(f.path("home"), real.join("files")).unwrap();
    }
    bin
}

#[test]
fn a_trash_that_leads_elsewhere_is_neither_shown_nor_emptied() {
    for link in ["files", "info", "bin"] {
        let f = Fixture::new("leads-away");
        let Some(far) = &f.far else { return };
        let bin = planted(&f, far, link);
        let before = f.tree();
        assert!(!f.trash.folders().contains(&bin), "{link}");
        assert_eq!((f.trash.list(), f.trash.list_in(&bin)), (vec![], vec![]));
        assert_eq!(f.trash.empty_older(time::now()), 0);
        // One that was listed before the link was put there.
        let item = Item {
            file: bin.join("files/Documents"),
            info: bin.join("info/Documents.trashinfo"),
            original: far.join("x"),
            deleted: None,
        };
        assert!(f.trash.purge(&item).is_err(), "{link}");
        assert!(f.trash.restore(&item).is_err(), "{link}");
        assert_eq!(f.tree(), before, "{link}");
    }
}

#[test]
fn the_trash_of_somebody_else_is_left_alone() {
    let f = Fixture::new("theirs");
    let Some(far) = &f.far else { return };
    let path = far.join("x");
    fs::write(&path, "x").unwrap();
    let item = f.trash.put(&path).unwrap();
    let bin = item.file.ancestors().nth(2).unwrap();
    if std::os::unix::fs::chown(bin, Some(12345), None).is_err() {
        return;
    }
    assert_eq!(f.trash.list(), []);
    assert!(f.trash.purge(&item).is_err() && item.file.exists());
}

#[test]
fn an_info_file_without_a_name_does_not_stand_for_everything() {
    let f = Fixture::new("nameless");
    let kept = f.trash.put(&f.write("a", "a")).unwrap();
    let info = kept.info.parent().unwrap();
    let text = "[Trash Info]\nPath=/x\nDeletionDate=2020-01-01T00:00:00\n";
    for name in ["", ".", ".."] {
        fs::write(info.join(format!("{name}.trashinfo")), text).unwrap();
    }
    assert_eq!(f.trash.empty_older(time::now() - 3600), 0);
    assert_eq!(f.trash.list(), std::slice::from_ref(&kept));
    assert_eq!(read(&kept.file), "a");
}

#[test]
fn what_a_disk_says_of_where_things_were_stays_on_it() {
    let f = Fixture::new("outside");
    let Some(far) = &f.far else { return };
    let path = far.join("in/holiday.jpg");
    let outside = f.path("autostart/holiday.jpg");
    for (said, back) in [
        ("in/holiday.jpg", "in/holiday.jpg"),
        (path.to_str().unwrap(), "in/holiday.jpg"),
        ("in/../../holiday.jpg", "holiday.jpg"),
        (outside.to_str().unwrap(), "holiday.jpg"),
    ] {
        write(&path, "x");
        let item = f.trash.put(&path).unwrap();
        fs::write(&item.info, format!("[Trash Info]\nPath={said}\n")).unwrap();
        let item = f.trash.list().remove(0);
        assert_eq!(item.original, far.join(back), "{said}");
        f.trash.restore(&item).unwrap();
        assert_eq!(read(&far.join(back)), "x");
        let _ = fs::remove_file(far.join("holiday.jpg"));
    }
    assert!(!f.path("autostart").exists());
}

/// The folders this process has open below `top`.
fn open_below(top: &Path) -> Vec<PathBuf> {
    let open = fs::read_dir("/proc/self/fd").unwrap().flatten();
    let paths = open.filter_map(|entry| fs::read_link(entry.path()).ok());
    paths.filter(|path| path.starts_with(top)).collect()
}

#[test]
fn nothing_is_held_open_on_another_disk_once_a_job_is_over() {
    let f = Fixture::new("held");
    let Some(far) = f.far.clone() else { return };
    let film = far.join("film.mkv");
    write(&film, "film");
    let done = f.run(Task::Trash(vec![film.clone()]));
    assert!(done.is_ok());
    assert_eq!(open_below(&far), [] as [PathBuf; 0]);
    write(&film, "newer");
    write(&f.path("film.mkv"), "newest");
    let mut over = Transfer::new(vec![f.path("film.mkv")], far.clone());
    over.otherwise = Conflict::Replace;
    assert!(f.run(Task::Copy(over)).is_ok());
    assert_eq!(open_below(&far), [] as [PathBuf; 0]);
    f.trash.put(&film).unwrap();
    assert_eq!(f.trash.list().len(), 3);
    assert_eq!(open_below(&far), [] as [PathBuf; 0]);
}

#[test]
fn a_disk_swapped_for_another_gets_its_own_trash() {
    let f = Fixture::new("swapped");
    let Some(far) = &f.far else { return };
    write(&far.join("one"), "one");
    write(&far.join("two"), "two");
    let mut throwing = f.trash.throwing();
    let first = throwing.put(&far.join("one")).unwrap();
    // The folder is another one from now on, at the same path.
    let bin = first.file.ancestors().nth(2).unwrap();
    fs::rename(bin, far.join("pulled out")).unwrap();
    fs::create_dir_all(bin.join("info")).unwrap();
    let second = f.trash.put_as(&Place::new(&far.join("two")).unwrap(), None);
    assert_eq!(read(&second.unwrap().file), "two");
}

#[test]
fn what_is_thrown_away_through_a_link_goes_to_the_trash_of_its_disk() {
    let f = Fixture::new("through-link");
    let Some(far) = f.far.clone() else { return };
    write(&far.join("photos/a.jpg"), "a");
    write(&far.join("photos/b.jpg"), "b");
    symlink("a.jpg", far.join("photos/link")).unwrap();
    let pictures = f.path("Pictures");
    symlink(far.join("photos"), &pictures).unwrap();
    let names = ["a.jpg", "link"];
    let paths = names.map(|name| pictures.join(name));
    let mut stack = Stack::default();
    f.done(Task::Trash(paths.to_vec()), &mut stack);
    let one = f.trash.put(&pictures.join("b.jpg")).unwrap();
    assert_eq!(one.original, far.join("photos/b.jpg"));
    let trash = far.join(format!(".Trash-{}", f.trash.user));
    let listed = f.trash.list();
    assert_eq!(listed.len(), 3);
    for item in &listed {
        assert_eq!(item.file.parent(), Some(&*trash.join("files")));
        assert_eq!(item.original.parent(), Some(&*far.join("photos")));
    }
    // The link went itself.
    assert!(trash.join("files/link").is_symlink());
    f.trash.restore(&one).unwrap();
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(read(&pictures.join("a.jpg")), "a");
    assert!(pictures.join("link").is_symlink() && f.trash.list().is_empty());
    // Found by either path, as one that another program threw away may say.
    f.trash.put(&far.join("photos/a.jpg")).unwrap();
    assert!(f.trash.index().has(&pictures.join("a.jpg")));
    // The link itself, whatever it leads to.
    let item = f.trash.put(&pictures).unwrap();
    assert!(item.original == pictures && item.file.is_symlink());
}

#[test]
fn the_disk_of_a_linked_folder_is_that_of_the_folder() {
    let f = Fixture::new("linked-disk");
    let Some(far) = f.far.clone() else { return };
    write(&far.join("photos/a.jpg"), "a");
    symlink(far.join("photos"), f.path("Pictures")).unwrap();
    // Asks the system which disks there are, and goes no further than looking.
    let folder = real(&f.path("Pictures/a.jpg"));
    let top = top_of(&folder);
    assert!(far.starts_with(&top), "{} is no disk", top.display());
}
