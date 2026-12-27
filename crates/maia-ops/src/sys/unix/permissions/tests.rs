use maia_testkit::{ADMINISTRATOR, has};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use super::*;
use crate::fixture::{Disk, Fixture};
use crate::job::Task;
use crate::undo::Stack;

fn set(f: &Fixture, name: &str, mode: u32) {
    fs::set_permissions(f.path(name), fs::Permissions::from_mode(mode)).unwrap();
}

fn mode(f: &Fixture, name: &str) -> u32 {
    fs::metadata(f.path(name)).unwrap().mode() & 0o7777
}

#[test]
fn all_that_is_inside_changes_and_nothing_outside() {
    let f = Fixture::new("permissions");
    f.write("top/doc.txt", "x");
    f.write("top/sub/run.sh", "x");
    f.write("outside.txt", "x");
    symlink(f.path("outside.txt"), f.path("top/link")).unwrap();
    set(&f, "top/doc.txt", 0o666);
    set(&f, "top/sub/run.sh", 0o744);
    set(&f, "outside.txt", 0o666);
    for name in ["top", "top/sub"] {
        set(&f, name, 0o755);
    }
    let group = fs::metadata(f.root()).unwrap().gid();
    let run = |set, clear, deep| {
        let change = Change {
            set,
            clear,
            owner: None,
            group: Some(group),
        };
        f.run(Task::Permissions {
            paths: vec![f.path("top")],
            change,
            deep,
        })
    };
    assert!(run(0o011, 0o002, true).is_ok());
    let modes = ["top", "top/sub", "top/doc.txt", "top/sub/run.sh"].map(|name| mode(&f, name));
    assert_eq!(modes, [0o755, 0o755, 0o664, 0o755]);
    assert_eq!(mode(&f, "outside.txt"), 0o666, "not through the link");
    // Every right taken away, from the innermost out.
    let outcome = run(0, 0o777, true);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(mode(&f, "top"), 0);
    // And given back, from the outside in.
    assert!(run(0o700, 0, true).is_ok());
    assert_eq!(
        (mode(&f, "top/sub"), mode(&f, "top/doc.txt")),
        (0o700, 0o600)
    );
    assert!(run(0o070, 0, false).is_ok());
    assert_eq!((mode(&f, "top"), mode(&f, "top/sub")), (0o770, 0o700));
    let gone = f.run(Task::Permissions {
        paths: vec![f.path("gone")],
        change: Change::default(),
        deep: true,
    });
    assert_eq!(gone.problems.len(), 1);
}

#[test]
fn another_disk_inside_is_left_as_it_is() {
    let f = Fixture::new("permissions-disk");
    f.write("top/a.txt", "x");
    let at = f.folder("top/disk");
    let Some(disk) = Disk::small(&at, 64) else {
        return;
    };
    f.write("top/disk/theirs.txt", "x");
    for name in ["top", "top/a.txt", "top/disk", "top/disk/theirs.txt"] {
        set(&f, name, 0o755);
    }
    let run = |name: &str| {
        f.run(Task::Permissions {
            paths: vec![f.path(name)],
            change: Change {
                clear: 0o055,
                ..Change::default()
            },
            deep: true,
        })
    };
    let outcome = run("top");
    let left = ["top", "top/a.txt", "top/disk", "top/disk/theirs.txt"].map(|name| mode(&f, name));
    // Who asks for the disk itself means it.
    let itself = run("top/disk").is_ok();
    let theirs = mode(&f, "top/disk/theirs.txt");
    drop(disk);
    assert_eq!(left, [0o700, 0o700, 0o755, 0o755]);
    assert_eq!(outcome.problems.len(), 1);
    assert!(outcome.problems[0].text.contains("mounted here"));
    assert!(itself);
    assert_eq!(theirs, 0o700);
}

#[test]
fn undo_gives_all_rights_back_also_where_none_were_left() {
    let f = Fixture::new("permissions-back");
    f.write("top/sub/doc.txt", "x");
    f.write("top/since.txt", "x");
    let names = ["top", "top/sub", "top/sub/doc.txt", "top/since.txt"];
    for (name, mode) in names.iter().zip([0o750, 0o755, 0o640, 0o600]) {
        set(&f, name, mode);
    }
    let task = |set, clear| Task::Permissions {
        paths: vec![f.path("top")],
        change: Change {
            set,
            clear,
            ..Change::default()
        },
        deep: true,
    };
    let mut stack = Stack::default();
    assert!(f.done(task(0, 0o777), &mut stack).is_ok());
    assert_eq!(mode(&f, "top"), 0);
    assert!(f.undo(&mut stack).is_ok());
    let modes = || names.map(|name| mode(&f, name));
    assert_eq!(modes(), [0o750, 0o755, 0o640, 0o600]);
    // What got others since is left alone.
    assert!(f.done(task(0o004, 0), &mut stack).is_ok());
    set(&f, "top/since.txt", 0o666);
    assert_eq!(f.undo(&mut stack).problems.len(), 1);
    assert_eq!(modes(), [0o750, 0o755, 0o640, 0o666]);
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!(modes(), [0o754, 0o755, 0o644, 0o666]);
}

#[test]
fn a_new_owner_does_not_cost_the_other_bits() {
    let f = Fixture::new("owner");
    let tool = f.write("tool", "x");
    set(&f, "tool", 0o6755);
    if !has(ADMINISTRATOR, rustix::process::geteuid().is_root()) {
        return;
    }
    let change = Change {
        owner: Some(12_345),
        ..Change::default()
    };
    let outcome = f.run(Task::Permissions {
        paths: vec![tool.clone()],
        change,
        deep: false,
    });
    assert!(outcome.is_ok());
    let about = fs::metadata(tool).unwrap();
    assert_eq!((about.uid(), about.mode() & 0o7777), (12_345, 0o6755));
}
