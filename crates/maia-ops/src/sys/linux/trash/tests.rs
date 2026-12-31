//! What is particular to the trash of the freedesktop.org specification. What every trash does is
//! tried in [`crate::trash`].

use maia_testkit::{ADMINISTRATOR, has};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::fixture::{Fixture, read, write};
use crate::job::{Conflict, Task};
use crate::undo::Stack;
use crate::{Transfer, Trash};

/// Where the trash of this person is on the disk with the highest folder `top`.
pub(crate) fn on_disk(top: &Path) -> PathBuf {
    top.join(format!(".Trash-{}", rustix::process::getuid().as_raw()))
}

/// The file that says where `item` was.
fn info_of(item: &Item) -> PathBuf {
    let bin = item.file.ancestors().nth(2).unwrap();
    bin.join("info")
        .join(info::of(item.file.file_name().unwrap()))
}

#[test]
fn another_disk_has_its_own_with_paths_from_its_top() {
    let f = Fixture::new("top");
    let Some(far) = f.other_disk() else {
        return;
    };
    fs::create_dir(far.join("deep")).unwrap();
    let path = far.join("deep/film.mkv");
    fs::write(&path, "film").unwrap();
    let item = f.trash.put(&path).unwrap();
    let user = rustix::process::getuid().as_raw();
    assert!(
        item.file
            .starts_with(far.join(format!(".Trash-{user}/files")))
    );
    assert!(read(&info_of(&item)).contains("Path=deep/film.mkv\n"));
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
    let Some(far) = f.other_disk() else {
        return;
    };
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
        let Some(far) = f.other_disk() else {
            return;
        };
        let bin = planted(&f, far, link);
        let before = f.tree();
        assert!(!f.trash.folders().contains(&bin), "{link}");
        assert_eq!(
            (f.trash.list(), f.trash.list_around(&bin.join("files"))),
            (vec![], vec![])
        );
        assert_eq!(f.trash.empty_older(time::now()), 0);
        // One that was listed before the link was put there.
        let item = Item {
            file: bin.join("files/Documents"),
            original: far.join("x"),
            deleted: None,
        };
        assert!(f.trash.purge(&item).is_err(), "{link}");
        assert!(f.trash.restore(&item).is_err(), "{link}");
        assert_eq!(f.tree(), before, "{link}");
    }
}

#[test]
fn a_trash_is_known_by_name_wherever_it_is() {
    let trash = Trash::at(Path::new("/t/Trash"), &[]);
    for (path, things, holds) in [
        ("/t/Trash/files", Some("/t/Trash/files"), true),
        ("/t/Trash/files/old/files", Some("/t/Trash/files"), true),
        (
            "/m/stick/.Trash-1000/files/a",
            Some("/m/stick/.Trash-1000/files"),
            true,
        ),
        (
            "/m/stick/.Trash/1000/files",
            Some("/m/stick/.Trash/1000/files"),
            true,
        ),
        ("/m/stick/.Trash/files", None, true),
        ("/t/Trash", None, true),
        ("/h/Trash/files", None, false),
        ("/m/files/a", None, false),
    ] {
        let path = Path::new(path);
        assert_eq!(trash.around(path), things.map(Path::new), "{path:?}");
        assert_eq!(trash.holds(path), holds, "{path:?}");
    }
}

#[test]
fn the_trash_of_somebody_else_is_left_alone() {
    let f = Fixture::new("theirs");
    let Some(far) = f.other_disk() else {
        return;
    };
    let path = far.join("x");
    fs::write(&path, "x").unwrap();
    let item = f.trash.put(&path).unwrap();
    let bin = item.file.ancestors().nth(2).unwrap();
    let given = std::os::unix::fs::chown(bin, Some(12345), None);
    if !has(ADMINISTRATOR, given.is_ok()) {
        return;
    }
    assert_eq!(f.trash.list(), []);
    assert!(f.trash.purge(&item).is_err() && item.file.exists());
}

#[test]
fn an_info_file_without_a_name_does_not_stand_for_everything() {
    let f = Fixture::new("nameless");
    let kept = f.trash.put(&f.write("a", "a")).unwrap();
    let info = info_of(&kept);
    let info = info.parent().unwrap();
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
    let Some(far) = f.other_disk() else {
        return;
    };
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
        fs::write(info_of(&item), format!("[Trash Info]\nPath={said}\n")).unwrap();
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
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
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
    let Some(far) = f.other_disk() else {
        return;
    };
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
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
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
    let trash = far.join(format!(".Trash-{}", rustix::process::getuid().as_raw()));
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
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    write(&far.join("photos/a.jpg"), "a");
    symlink(far.join("photos"), f.path("Pictures")).unwrap();
    // Asks the system which disks there are, and goes no further than looking.
    let folder = real_of(&f.path("Pictures/a.jpg"));
    let top = top_of(&folder);
    assert!(far.starts_with(&top), "{} is no disk", top.display());
}

/// Names here are any bytes but two, of which many end up in one trash under one name.
#[test]
fn whatever_it_was_called_comes_back_from_where_it_was() {
    let f = Fixture::new("any-name");
    f.folder("two");
    maia_testkit::cases(100, |dice| {
        let mut taken = Vec::new();
        for number in 0..=dice.below(6) {
            let mut name = if dice.once_in(3) {
                b"photo.jpg".to_vec()
            } else {
                dice.bytes(255)
            };
            name.retain(|&byte| byte != 0 && byte != b'/');
            let Ok(name) = valid(OsStr::from_bytes(&name)) else {
                continue;
            };
            let folder = f.path(dice.one_of(&["", "two"]));
            let path = folder.join(name);
            if path.symlink_metadata().is_err() {
                fs::write(&path, number.to_string()).unwrap();
                taken.push((f.trash.put(&path).unwrap(), path, number));
            }
        }
        let listed = f.trash.list();
        assert_eq!(listed.len(), taken.len());
        for (item, path, number) in taken {
            assert!(!path.exists() && listed.contains(&item), "{item:?}");
            assert_eq!(item.original, path);
            f.trash.restore(&item).unwrap();
            assert_eq!(read(&path), number.to_string());
            fs::remove_file(path).unwrap();
        }
        assert_eq!(f.trash.list(), []);
    });
}
