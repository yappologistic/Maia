use std::fs;

use maia_testkit::link;

use super::*;
use crate::fixture::{Fixture, tree};
use crate::undo::Stack;

fn dated(f: &Fixture, name: &str, at: SystemTime) {
    let file = fs::File::options().write(true).open(f.path(name)).unwrap();
    file.set_modified(at).unwrap();
}

fn moment(milliseconds: u64) -> Option<SystemTime> {
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(1_800_000_000_000 + milliseconds))
}

#[test]
fn newer_allows_for_disks_that_round() {
    assert!(!newer(moment(1999), moment(0)) && !newer(moment(2000), moment(0)));
    assert!(newer(moment(2001), moment(0)));
    assert!(newer(moment(0), None));
    assert!(!newer(None, moment(0)) && !newer(None, None));
}

#[test]
fn marks_tell_what_only_one_has_and_which_is_newer() {
    let entry = |name: &'static str, folder, size, at| Entry {
        name: name.as_bytes(),
        folder,
        size,
        modified: moment(at),
    };
    let ours = [
        entry("same", false, 1, 0),
        entry("newer", false, 1, 9000),
        entry("size", false, 1, 0),
        entry("only", false, 1, 0),
        entry("kind", true, 1, 0),
        entry("folder", true, 1, 9000),
    ];
    let theirs = [
        entry("same", false, 1, 0),
        entry("newer", false, 2, 0),
        entry("size", false, 2, 0),
        entry("kind", false, 1, 0),
        entry("folder", true, 1, 0),
    ];
    let (only, newer, size) = (Some(Mark::Only), Some(Mark::Newer), Some(Mark::Size));
    assert_eq!(marks(&ours, &theirs), [None, newer, size, only, only, None]);
    // The older one says only that its size is another.
    assert_eq!(marks(&theirs, &ours), [None, size, size, only, None]);
}

#[test]
fn one_folder_in_the_other_plans_nothing() {
    let f = Fixture::new("inside");
    f.write("photos/2026/a.jpg", "a");
    f.write("photos-old/b.jpg", "b");
    if !link(f.path("photos/2026"), &f.path("this-year")) {
        return;
    }
    let paths = ["photos", "this-year", "photos-old"].map(|name| f.path(name));
    let [photos, year, old] = &paths;
    assert!(one_inside_other(photos, year) && one_inside_other(year, photos));
    assert!(!one_inside_other(photos, photos) && !one_inside_other(photos, old));
    let cancel = Cancel::new();
    assert_eq!(plan(year, photos, &cancel), Some(Plan::default()));
    assert_ne!(plan(photos, old, &cancel), Some(Plan::default()));
    cancel.cancel();
    assert_eq!(plan(photos, old, &cancel), None);
    assert_eq!(differs(photos, old, &cancel), None);
}

#[test]
fn a_plan_carried_out_makes_both_the_same_and_is_taken_back() {
    let f = Fixture::new("plan");
    f.write("a/same.txt", "same");
    f.write("b/same.txt", "same");
    f.write("a/sub/new.txt", "new");
    f.write("a/sub/deep/edit.txt", "newer");
    f.write("b/sub/deep/edit.txt", "old");
    f.write("a/fresh/inner.txt", "x");
    f.write("b/sub/only-there.txt", "extra");
    f.write("a/other/x", "a folder here");
    f.write("b/other", "a file there");
    let old = SystemTime::now() - Duration::from_secs(3600);
    dated(&f, "b/sub/deep/edit.txt", old);
    let (a, b) = (f.path("a"), f.path("b"));
    let cancel = Cancel::new();
    let differ = |a: &str, b: &str| differs(&f.path(a), &f.path(b), &cancel).unwrap();
    assert!(differ("a", "b") && differ("a/sub", "b/sub") && !differ("a/sub", "a/sub"));
    let plan = plan(&a, &b, &cancel).unwrap();
    let both = |name: &str| (a.join(name), b.join(name));
    assert_eq!(plan.copy, [both("fresh"), both("sub/new.txt")]);
    assert_eq!(plan.update, [both("other"), both("sub/deep/edit.txt")]);
    assert_eq!(plan.extra, [b.join("sub/only-there.txt")]);
    assert_eq!(plan.bytes, 1 + 3 + 13 + 5);
    let before = f.tree();
    let mut stack = Stack::default();
    f.done(plan.task(true).unwrap(), &mut stack);
    assert_eq!(tree(&a), tree(&b));
    assert!(!differ("a", "b"));
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
    let mut found = Vec::new();
    let pairs = [(f.path("a/sub/deep"), f.path("a/sub/deep")), both("sub")];
    look_inside(&pairs, &cancel, |index| found.push(index));
    assert_eq!(found, [1]);
}

#[test]
fn a_file_cut_off_there_is_told_though_it_is_not_older() {
    let f = Fixture::new("plan-differs");
    let before = SystemTime::now() - Duration::from_secs(3600);
    for (name, here, there) in [
        ("film", "the whole film", "the wh"),
        ("newer there", "old", "changed there"),
        ("same", "same", "same"),
    ] {
        f.write(&format!("a/{name}"), here);
        dated(&f, &format!("a/{name}"), before);
        f.write(&format!("b/{name}"), there);
    }
    dated(&f, "b/film", before);
    f.write("a/link", "a file here");
    dated(&f, "a/link", before);
    if !link("same", &f.path("b/link")) {
        return;
    }
    let (a, b) = (f.path("a"), f.path("b"));
    let plan = plan(&a, &b, &Cancel::new()).unwrap();
    let differs = ["film", "link", "newer there"].map(|name| b.join(name));
    assert_eq!(plan.differs, differs);
    assert!(plan.task(true).is_none(), "nobody but the person can tell");
}

#[test]
fn what_cannot_be_listed_is_neither_empty_nor_the_same() {
    let f = Fixture::new("unlisted");
    f.write("a/top.txt", "t");
    f.write("b/music/y.flac", "y");
    let missing = f.path("a/music");
    // A folder by its name on one side that leads out: neither listed nor followed.
    if !link(f.path("b"), &missing) {
        return;
    }
    let cancel = Cancel::new();
    let gone = plan(&f.path("nowhere"), &f.path("b"), &cancel).unwrap();
    assert_eq!(gone.unreadable, [f.path("nowhere")]);
    assert!(gone.extra.is_empty() && gone.copy.is_empty());
    assert_eq!(
        differs(&f.path("nowhere"), &f.path("nowhere"), &cancel),
        Some(true)
    );
}

#[cfg(unix)]
#[test]
fn what_may_not_be_read_is_not_taken_for_empty() {
    use std::os::unix::fs::PermissionsExt;
    // The administrator may read everything.
    let is_like_others = !rustix::process::geteuid().is_root();
    if !maia_testkit::has("a person whom rights keep out", is_like_others) {
        return;
    }
    let f = Fixture::new("shut");
    f.write("a/top.txt", "t");
    f.write("b/music/y.flac", "y");
    f.write("a/music/x.flac", "x");
    let missing = f.path("a/music");
    let shut = |mode| fs::set_permissions(&missing, fs::Permissions::from_mode(mode)).unwrap();
    shut(0o000);
    let plan = plan(&f.path("a"), &f.path("b"), &Cancel::new()).unwrap();
    shut(0o755);
    assert_eq!(plan.unreadable, [missing]);
    assert!(plan.extra.is_empty() && plan.update.is_empty(), "{plan:?}");
    assert_eq!(plan.copy.len(), 1);
}

#[test]
fn what_a_system_keeps_at_the_top_of_a_disk_is_no_part_of_a_sync() {
    let f = Fixture::new("disk-tops");
    f.write("stick/$RECYCLE.BIN/S-1/gone.txt", "gone");
    f.write("stick/.Trash-1000/files/gone.txt", "gone");
    f.write("stick/a.txt", "a");
    // Lower down it is anybody's.
    f.write("stick/copy/.Trash-1000/b.txt", "b");
    f.folder("here");
    let (here, stick) = (f.path("here"), f.path("stick"));
    let taken = plan(&stick, &here, &Cancel::new()).unwrap();
    let names = ["a.txt", "copy"];
    assert_eq!(taken.copy, names.map(|at| (stick.join(at), here.join(at))));
    let mirrored = plan(&here, &stick, &Cancel::new()).unwrap();
    assert_eq!(mirrored.extra, names.map(|at| stick.join(at)));
}

/// As between the disk of a Mac and an older one for its copies, which writes each accent as a sign
/// of its own. Taken for two names, everything with one would be copied and thrown away each time.
#[test]
fn a_name_written_in_two_ways_is_one_where_the_system_has_it_so() {
    let is_one = cfg!(target_os = "macos");
    let f = Fixture::new("two-ways");
    let (joined, apart) = ("\u{e9}t\u{e9}", "e\u{301}te\u{301}");
    let at = SystemTime::now() - Duration::from_secs(3600);
    for (side, name) in [("a", joined), ("b", apart)] {
        for file in ["photo", name] {
            f.write(&format!("{side}/{name}/{file}"), "text");
            dated(&f, &format!("{side}/{name}/{file}"), at);
        }
    }
    let cancel = Cancel::new();
    let look = || plan(&f.path("a"), &f.path("b"), &cancel).unwrap();
    assert_eq!(look() == Plan::default(), is_one, "{:?}", look());
    let is_other = differs(&f.path("a"), &f.path("b"), &cancel);
    assert_eq!(is_other, Some(!is_one));
    let entry = |name| Entry {
        name,
        folder: false,
        size: 1,
        modified: moment(0),
    };
    let marked = marks(&[entry(joined.as_bytes())], &[entry(apart.as_bytes())]);
    assert_eq!(marked, [(!is_one).then_some(Mark::Only)]);
    // Two of a kind on one side: nobody can say which is meant.
    let both = [entry(joined.as_bytes()), entry(apart.as_bytes())];
    let half = "e\u{301}t\u{e9}".as_bytes();
    assert_eq!(marks(&both, &[entry(half)]), [Some(Mark::Only); 2]);
    assert_eq!(marks(&both, &both), [None; 2]);
    if is_one {
        // What is newer goes where the old one is, and nothing is only there.
        f.write(&format!("a/{joined}/{joined}"), "changed");
        let there = f.path(&format!("b/{apart}/{apart}"));
        let plan = look();
        assert_eq!(plan.update.len(), 1, "{plan:?}");
        assert_eq!(plan.update[0].1, there);
        assert!(plan.extra.is_empty() && plan.copy.is_empty());
    }
}
