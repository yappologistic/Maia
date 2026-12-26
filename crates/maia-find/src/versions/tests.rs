use std::os::unix::fs::PermissionsExt;

use maia_base::mounts;

use super::*;
use crate::testing::{Tree, until};

const NOW: i64 = 1_791_792_001;
const DAY: i64 = 86_400;

/// A file with snapshots of every sort, and the table of mounts that leads to them.
fn fixture(name: &str) -> (Tree, PathBuf, Vec<Mount>) {
    let tree = Tree::new(name);
    let file = tree.file("vol/docs/report.txt", "fourth draft, the one in use\n");
    tree.written("vol/docs/report.txt", NOW);
    let snapshot = |number: u32, date: &str, told: &str, text: Option<(&str, i64)>| {
        let at = format!("vol/.snapshots/{number}");
        tree.folder(&format!("{at}/snapshot/docs"));
        let info = format!(
            "<?xml version=\"1.0\"?>\n<snapshot>\n  <num>{number}</num>\n  <date>{date}</date>\n  \
             <description>{told}</description>\n  <cleanup>timeline</cleanup>\n</snapshot>\n"
        );
        tree.file(&format!("{at}/info.xml"), info);
        if let Some((text, days)) = text {
            let copy = format!("{at}/snapshot/docs/report.txt");
            tree.file(&copy, text);
            tree.written(&copy, NOW - days * DAY);
        }
    };
    // 5 has the file as it is now, 4 has none, 2 has what 3 has under another time, and 1 is as
    // long as 3 with other words.
    snapshot(
        5,
        "2026-10-12 06:00:00",
        "timeline",
        Some(("fourth draft, the one in use\n", 0)),
    );
    snapshot(4, "2026-10-11 06:00:00", "timeline", None);
    snapshot(
        3,
        "2026-10-10 06:00:00",
        "before &amp; after",
        Some(("third\n", 2)),
    );
    snapshot(2, "2026-10-09 06:00:00", "", Some(("third\n", 3)));
    snapshot(1, "2026-10-08 06:00:00", "first", Some(("frist\n", 4)));
    tree.file("vol/.snapshots/0/snapshot/docs/report.txt", "zero");
    let top = "top/timeshift-btrfs/snapshots/2026-10-07_09-00-00";
    tree.file(
        &format!("{top}/@home/docs/report.txt"),
        "an old btrfs copy\n",
    );
    let info = r#"{"created" : "1791363600", "tags" : "D", "comments" : "before update"}"#;
    tree.file(&format!("{top}/info.json"), info);
    let copied = "back up/timeshift/snapshots/2026-10-06_10-00-00";
    let whole = file.strip_prefix("/").unwrap().display();
    tree.file(
        &format!("{copied}/localhost/{whole}"),
        "rsync copy, the oldest\n",
    );
    tree.file(&format!("{copied}/info.json"), r#"{"tags" : "W M"}"#);
    let root = tree.root().display();
    let table = format!(
        "40 1 0:33 /@ / rw,noatime shared:1 - btrfs /dev/sda2 rw,subvol=/@\n\
         60 40 0:50 /@home {root}/vol rw,noatime shared:9 - btrfs /dev/sdb1 rw,subvol=/@home\n\
         61 40 0:50 / {root}/top rw,noatime - btrfs /dev/sdb1 rw,subvolid=5,subvol=/\n\
         62 40 8:17 / {root}/back\\040up rw,relatime shared:11 - ext4 /dev/sdc1 rw\n\
         63 40 0:60 / {root}/net rw shared:12 - nfs4 nas:/x rw\nnot a line\n"
    );
    let mounts = mounts::written(&tree.file("table", table));
    assert_eq!(mounts.len(), 5);
    (tree, file, mounts)
}

fn texts(found: &Found) -> Vec<(String, &str, Keeper)> {
    let text = |version: &Version| std::fs::read_to_string(&version.path).unwrap();
    let versions = found.versions.iter();
    versions
        .map(|version| (text(version), &*version.label, version.keeper))
        .collect()
}

#[test]
fn versions_come_newest_first_and_only_where_something_changed() {
    let (tree, file, mounts) = fixture("versions");
    let look = |file: &Path| find(file, &mounts, &Cancel::new());
    let found = look(&file);
    let wanted = [
        ("third\n".into(), "before & after", Keeper::Snapper),
        ("frist\n".into(), "first", Keeper::Snapper),
        (
            "an old btrfs copy\n".into(),
            "before update",
            Keeper::Timeshift,
        ),
        (
            "rsync copy, the oldest\n".into(),
            "weekly, monthly",
            Keeper::Timeshift,
        ),
    ];
    assert_eq!(texts(&found), wanted);
    let third = &found.versions[0];
    assert_eq!((third.size, third.modified), (6, NOW - 2 * DAY));
    assert_eq!(third.taken, snapshot::utc("2026-10-10 06:00:00"));
    assert_eq!(
        found.versions[2].taken,
        Some(1_791_363_600),
        "as it says itself"
    );
    let named = time::from_local(2026, 10, 6, 10, 0, 0);
    assert_eq!(found.versions[3].taken, named, "by its name, in local time");
    assert_eq!((found.snapshots, found.locked.len()), (7, 0));
    // By a path with a link in it, the same.
    tree.link(tree.path("vol/docs"), "short");
    assert_eq!(
        look(&tree.path("short/report.txt")).versions,
        found.versions
    );
    tree.file("vol/docs/new.txt", "new");
    let none = look(&tree.path("vol/docs/new.txt"));
    assert_eq!((none.versions.len(), none.snapshots), (0, 7));
    assert_eq!(
        none.empty_note(),
        "The snapshots hold no earlier version of this file."
    );
    let nowhere = find(&file, &[], &Cancel::new());
    assert_eq!(
        nowhere.empty_note(),
        "This disk keeps no snapshots of this file's folder."
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(find(&file, &mounts, &cancel), Found::default());
}

#[test]
fn a_link_in_a_snapshot_does_not_lead_out_of_it() {
    let (tree, file, mounts) = fixture("versions-link");
    let docs = tree.path("vol/.snapshots/3/snapshot/docs");
    std::fs::remove_dir_all(&docs).unwrap();
    tree.file("elsewhere/report.txt", "not a version of it");
    tree.link(tree.path("elsewhere"), "vol/.snapshots/3/snapshot/docs");
    std::fs::remove_file(tree.path("vol/.snapshots/1/snapshot/docs/report.txt")).unwrap();
    let secret = tree.file("secret", "a secret");
    tree.link(secret, "vol/.snapshots/1/snapshot/docs/report.txt");
    let found = find(&file, &mounts, &Cancel::new());
    let first = texts(&found).remove(0);
    assert_eq!(
        first,
        ("third\n".into(), "timeline", Keeper::Snapper),
        "number 2 is the newest"
    );
    assert_eq!(found.versions.len(), 3);
}

#[test]
fn what_only_an_administrator_can_read_is_said() {
    let (tree, file, mounts) = fixture("versions-locked");
    let folder = tree.path("vol/.snapshots");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o0)).unwrap();
    let found = find(&file, &mounts, &Cancel::new());
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Who runs this as root can read it.
    if !rustix::process::geteuid().is_root() {
        assert_eq!(found.locked, [Keeper::Snapper]);
        assert_eq!(found.versions.len(), 2, "the others are still found");
    }
    let mut found = Found::default();
    assert_eq!(found.locked_note(), None);
    found.lock(Keeper::Snapper);
    found.lock(Keeper::Snapper);
    let one = "Snapper's snapshots here can only be read by an administrator.";
    assert_eq!(found.empty_note(), one);
    found.lock(Keeper::Timeshift);
    let both = "The snapshots here can only be read by an administrator.";
    assert_eq!(found.locked_note().as_deref(), Some(both));
}

#[test]
fn dates_are_read_strictly() {
    let utc = snapshot::utc;
    assert_eq!(utc("2026-10-12 08:00:01"), Some(NOW));
    assert_eq!(utc("2000-02-29 23:59:59"), Some(951_868_799));
    assert_eq!(utc("1970-01-01 00:00:00"), Some(0));
    for odd in [
        "2026-13-01 00:00:00",
        "2026-10-12",
        "99999999999-1-1 0:0:0",
        "2026-1-1 25:0:0",
        "",
    ] {
        assert_eq!(utc(odd), None, "{odd}");
    }
}

#[test]
fn a_copy_is_named_after_its_day() {
    let day = time::format(NOW, "%Y-%m-%d");
    let named = |path: &str, at| copy_name(Path::new(path), at).into_string().unwrap();
    assert_eq!(
        named("/x/report.txt", Some(NOW)),
        format!("report (from {day}).txt")
    );
    assert_eq!(named("/x/Makefile", None), "Makefile (from a snapshot)");
    assert_eq!(named("/x/.profile", None), ".profile (from a snapshot)");
}

#[test]
fn the_search_is_done_aside() {
    let (tree, file, _) = fixture("versions-start");
    let line = format!("1 1 0:1 / {}/vol rw - xfs x rw\n", tree.root().display());
    let table = tree.file("table", line);
    let mut versions = Versions::start(file, move || mounts::written(&table), Wake::none());
    until(|| versions.poll().then_some(()));
    assert_eq!(
        versions.found().unwrap().versions.len(),
        2,
        "by the table given"
    );
}
