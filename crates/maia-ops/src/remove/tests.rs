use std::fs;
use std::time::Duration;

use maia_testkit::link;

use super::*;
use crate::fixture::{Disk, Fixture, tree};

fn state() -> State {
    State::new(maia_base::Wake::none())
}

#[test]
fn a_link_goes_and_what_it_leads_to_stays() {
    let f = Fixture::new("links");
    f.write("real/keep.txt", "keep");
    f.write("box/x", "x");
    if !link(f.path("real"), &f.path("link")) || !link(f.path("real"), &f.path("box/link")) {
        return;
    }
    let state = state();
    for name in ["link", "box"] {
        everything(&f.place(name), &state).unwrap();
    }
    assert_eq!(f.tree(), ["real/", "real/keep.txt: keep"]);
    assert_eq!(state.progress().files.done, 2);
}

#[test]
fn a_junction_goes_and_what_it_leads_to_stays() {
    let f = Fixture::new("junctions");
    f.write("real/keep.txt", "keep");
    f.write("box/inner/x", "x");
    let made = ["door", "box/door", "box/inner/door"]
        .map(|name| maia_testkit::junction(&f.path("real"), &f.path(name)));
    if made != [true; 3] {
        return;
    }
    everything(&f.place("door"), &state()).unwrap();
    assert!(!f.path("door").exists());
    f.trash.put(&f.path("box/door")).unwrap();
    everything(&f.place("box"), &state()).unwrap();
    for item in f.trash.list() {
        f.trash.purge(&item).unwrap();
    }
    assert_eq!(f.tree(), ["real/", "real/keep.txt: keep"]);
}

/// Something that is mounted, so that nothing would come of it if it were not refused.
#[cfg(target_os = "linux")]
#[test]
fn what_the_computer_needs_is_neither_moved_nor_deleted() {
    use crate::administrator::Errand;
    use crate::job::Task;
    let f = Fixture::new("needed");
    let needed = PathBuf::from("/proc");
    let tasks = [
        Task::Delete(vec![needed.clone()]),
        Task::Trash(vec![needed.clone()]),
        Task::Rename(vec![(needed.clone(), "other".into())]),
        Task::Move(crate::Transfer::new(vec![needed.clone()], f.root())),
        Task::Administrator(Errand::Delete(vec![needed])),
    ];
    for task in tasks {
        let outcome = f.run(task.clone());
        let said = outcome.problems.first().map(ToString::to_string);
        let is_said = said.is_some_and(|said| said.contains("can't do without it"));
        assert!(is_said, "{task:?}: {:?}", outcome.problems);
    }
    assert_eq!(f.tree().len(), 0);
}

#[test]
fn wide_and_deep_folders_go_whole() {
    let f = Fixture::new("wide");
    for n in 0..500 {
        f.write(&format!("box/{}/{}/{n}", n % 7, n % 3), "x");
    }
    f.folder("box/empty/empty");
    everything(&f.place("box"), &state()).unwrap();
    assert_eq!(f.tree().len(), 0);
}

#[test]
fn what_cannot_go_stays_with_the_folders_above_it() {
    let f = Fixture::new("mounted");
    f.write("box/a/x", "x");
    f.write("box/b/x", "x");
    let mount = f.folder("box/b/disk");
    let Some(disk) = Disk::small(&mount, 64) else {
        return;
    };
    crate::fixture::write(&mount.join("precious"), "precious");
    let failure = everything(&f.place("box"), &state()).unwrap_err();
    let left = tree(f.root());
    drop(disk);
    assert_eq!(failure.path, mount);
    assert!(failure.error.to_string().contains("mounted here"));
    let stays = [
        "box/",
        "box/b/",
        "box/b/disk/",
        "box/b/disk/precious: precious",
    ];
    assert_eq!(left, stays);
}

#[cfg(unix)]
#[test]
fn read_only_folders_go_only_when_they_are_ours() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new("read-only");
    f.write("box/inner/x", "x");
    let mode = |name: &str, mode| {
        fs::set_permissions(f.path(name), fs::Permissions::from_mode(mode)).unwrap();
    };
    mode("box/inner", 0o500);
    if !rustix::process::geteuid().is_root() {
        assert!(everything(&f.place("box"), &state()).is_err());
        assert!(f.path("box/inner/x").exists());
    }
    ours(&f.place("box")).unwrap();
    assert!(!f.path("box").exists());
}

type Change = fn(&Path);

#[test]
fn an_original_that_changed_meanwhile_stays_whole() {
    let f = Fixture::new("changed");
    for n in 0..10 {
        f.write(&format!("box/{n}/a.txt"), "a");
    }
    // Two names of one file: taking away the first does not make the second a changed one.
    f.write("box/1/b.txt", "b");
    fs::hard_link(f.path("box/1/b.txt"), f.path("box/2/b.txt")).unwrap();
    let top = f.place("box");
    let changes: [(&str, Change); 4] = [
        // Its date says that it was not touched, as one set by a clock that is behind would.
        ("box/7/a.txt", |path| {
            let written = path.metadata().unwrap().modified().unwrap();
            fs::write(path, "written to since").unwrap();
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(written).unwrap();
        }),
        ("box/7", |path| fs::write(path.join("new"), "n").unwrap()),
        ("box/1/b.txt", |path| fs::write(path, "longer").unwrap()),
        ("box/3", |path| {
            fs::rename(path, path.with_file_name("other")).unwrap();
            fs::create_dir(path).unwrap();
        }),
    ];
    for (path, change) in changes {
        let seen = Seen::of(&top, &state());
        std::thread::sleep(Duration::from_millis(20));
        change(&f.path(path));
        let before = f.tree();
        let failure = original(&top, &seen).unwrap_err();
        assert!(failure.path.starts_with(f.path("box")), "{path}");
        assert!(failure.error.to_string().contains("it changed while"));
        assert_eq!(f.tree(), before, "{path}");
    }
    original(&top, &Seen::of(&top, &state())).unwrap();
    assert!(!f.path("box").exists());
}

#[test]
fn what_comes_while_an_original_is_going_stays() {
    let f = Fixture::new("late");
    // More beside each other than can be open at once.
    for n in 0..1100 {
        f.folder(&format!("box/0/{n} folder"));
    }
    for n in 0..200 {
        f.write(&format!("box/{}/{n}", n % 5), "a");
    }
    let top = f.place("box");
    let seen = Seen::of(&top, &state());
    std::thread::sleep(Duration::from_millis(20));
    // After `original` looked at all of it.
    f.write("box/2/late", "not in the copy");
    f.write("box/late", "not in the copy");
    f.write("box/4/4", "changed");
    let failure = Removal::run(&top, None, false, Some(&seen)).unwrap_err();
    assert!(failure.error.to_string().contains("it changed while"));
    for (path, text) in [
        ("box/2/late", "not in the copy"),
        ("box/late", "not in the copy"),
        ("box/4/4", "changed"),
    ] {
        assert_eq!(f.read(path), text);
    }
    assert!(!f.path("box/1").exists());
}

#[test]
fn a_cancelled_delete_stops() {
    let f = Fixture::new("stop");
    for n in 0..100 {
        f.write(&format!("box/{n}"), "x");
    }
    let state = state();
    state.cancel();
    assert!(everything(&f.place("box"), &state).is_err());
    assert_eq!(fs::read_dir(f.path("box")).unwrap().count(), 100);
}
