use super::*;
use crate::testing::{Tree, until};

/// 500,000 bytes in two levels, a file of 400,000, a folder of 10 bytes, and an empty one.
fn fixture() -> (Tree, Books) {
    let tree = Tree::new();
    tree.file("at/Big/a.bin", vec![1; 300_000]);
    tree.file("at/Big/Sub/b.bin", vec![2; 200_000]);
    tree.file("at/movie.mkv", vec![3; 400_000]);
    tree.file("at/Small/c.txt", "ten bytes!");
    tree.folder("at/Empty");
    let books = Books {
        growth: tree.path("growth"),
        disks: tree.path("disks"),
    };
    (tree, books)
}

fn counted(space: &mut Space, totals: &mut Totals) {
    until(|| {
        totals.poll();
        space.poll(Some(totals));
        (!space.is_counting() && space.due().is_none()).then_some(())
    });
}

fn rows(space: &Space) -> Vec<(&str, Option<u64>)> {
    let rows = (0..space.count()).filter_map(|row| space.row(row));
    rows.map(|item| (item.name.to_str().unwrap(), item.size))
        .collect()
}

#[test]
fn a_folder_that_changed_since_it_was_added_up_is_added_up_again() {
    let (tree, books) = fixture();
    let mut totals = Totals::new(Wake::none());
    totals.want(&tree.path("at"));
    until(|| totals.poll().then_some(()));
    let small = tree.file("at/Small/more.txt", "some more");
    totals.forget(small.parent().unwrap());
    let mut space = Space::start(tree.path("at"), books, Wake::none());
    counted(&mut space, &mut totals);
    assert!(
        rows(&space).contains(&("Small", Some(19))),
        "{:?}",
        rows(&space)
    );
}

#[test]
fn the_biggest_come_first_as_sizes_come_in() {
    let (tree, books) = fixture();
    let mut totals = Totals::new(Wake::none());
    let mut space = Space::start(tree.path("at"), books, Wake::none());
    // Without the totals it is read, and nothing is added up.
    until(|| space.poll(None).then_some(()));
    let first = [
        ("movie.mkv", Some(400_000)),
        ("Big", None),
        ("Empty", None),
        ("Small", None),
    ];
    assert_eq!(rows(&space), first);
    assert!(space.is_counting() && totals.is_idle());
    space.select(3);
    counted(&mut space, &mut totals);
    let all = [
        ("Big", Some(500_000)),
        ("movie.mkv", Some(400_000)),
        ("Small", Some(10)),
        ("Empty", Some(0)),
    ];
    assert_eq!(rows(&space), all);
    assert_eq!(space.total(), 900_010);
    assert_eq!(space.cursor(), 2, "the cursor stayed on its item");
    let ring = space.ring();
    let keys: Vec<Key> = ring.slices.iter().map(|slice| slice.key).collect();
    assert_eq!(keys, [Key::Row(0), Key::Row(1), Key::Others]);
    assert_eq!((ring.others, ring.others_size), (1, 10));
    assert_eq!(ring.slice_of(1).map(|(place, _)| place), Some(1));
    assert_eq!(ring.slice_of(4).map(|(place, _)| place), Some(2));
    assert_eq!(ring.at(0.9).map(|slice| slice.key), Some(Key::Row(1)));
    let end = ring.slices[2];
    assert!((end.start + end.share - 1.0).abs() < 1e-5);
    let area = Area {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };
    assert_eq!(space.map(area).len(), 3);
    assert!(space.disk().is_some());
}

#[test]
fn a_link_is_not_entered() {
    let (tree, books) = fixture();
    if !tree.link("Big", "at/a link") {
        return;
    }
    let mut totals = Totals::new(Wake::none());
    let mut space = Space::start(tree.path("at"), books, Wake::none());
    counted(&mut space, &mut totals);
    let rows = rows(&space);
    let link = rows.iter().position(|row| row.0 == "a link").unwrap();
    assert!(rows[link].1 < Some(10) && !space.enter(link));
}

#[test]
fn one_goes_in_and_out_but_not_above_the_start() {
    let (tree, books) = fixture();
    let mut totals = Totals::new(Wake::none());
    let mut space = Space::start(tree.path("at"), books, Wake::none());
    counted(&mut space, &mut totals);
    assert!(space.enter(0));
    counted(&mut space, &mut totals);
    assert_eq!(space.folder(), tree.path("at/Big"));
    assert_eq!(
        rows(&space),
        [("a.bin", Some(300_000)), ("Sub", Some(200_000))]
    );
    assert!(space.up());
    counted(&mut space, &mut totals);
    assert_eq!(space.current().unwrap().name, "Big");
    assert!(!space.up());
}

#[test]
fn what_grew_is_told_against_an_earlier_day() {
    let (tree, books) = fixture();
    let day = time::local_day(time::now()) - 3;
    let sizes = [
        ("Big", 499_000),
        ("movie.mkv", 1),
        ("gone", 7),
        ("Small", 10),
        ("Empty", 0),
    ];
    let before = Reading {
        day,
        at: time::now() - 3 * 86_400,
        folder: tree.path("at"),
        sizes: sizes.map(|(name, size)| (name.into(), size)).into(),
    };
    growth::note(&books.growth, &before).unwrap();
    let mut totals = Totals::new(Wake::none());
    let mut space = Space::start(tree.path("at"), books.clone(), Wake::none());
    counted(&mut space, &mut totals);
    assert_eq!(space.before(), Some(&before));
    let changes: Vec<Option<i64>> = (0..4)
        .map(|row| space.change(space.row(row).unwrap()))
        .collect();
    assert_eq!(changes, [Some(1000), Some(399_999), Some(0), Some(0)]);
    space.sort_by_change(true);
    assert_eq!(rows(&space)[0].0, "movie.mkv");
    let first = space.ring().slices.first().map(|slice| slice.key);
    assert_eq!(first, Some(Key::Row(1)), "the ring keeps the biggest first");
    let big = space.row(1).unwrap();
    assert_eq!((space.earlier(big), space.peak()), (Some(499_000), 500_000));
    // Kept in its turn, once all was added up.
    let kept = until(|| {
        growth::earlier(&books.growth, &tree.path("at"), day + 4).filter(|kept| kept.day > day)
    });
    assert_eq!((kept.day, kept.total()), (day + 3, 900_010));
    assert_eq!(disks::days(&books.disks, &disks::top(tree.root())).len(), 1);
}

#[test]
fn what_is_checked_leaves_the_list() {
    let (tree, books) = fixture();
    let mut totals = Totals::new(Wake::none());
    let mut space = Space::start(tree.path("at"), books, Wake::none());
    counted(&mut space, &mut totals);
    space.toggle(1);
    space.toggle(2);
    space.toggle(3);
    space.toggle(3);
    space.select(2);
    assert_eq!(space.checked(), (2, 400_010));
    let mut gone = space.take_checked();
    gone.sort();
    assert_eq!(gone, [tree.path("at/Small"), tree.path("at/movie.mkv")]);
    assert_eq!(rows(&space).len(), 2);
    assert_eq!((space.cursor(), space.checked()), (1, (0, 0)));
}

#[test]
fn a_whole_disk_starts_at_its_top() {
    let (tree, books) = fixture();
    let mut space = Space::start_on_disk(tree.path("at"), books, Wake::none());
    assert!(!space.up());
    until(|| space.poll(None).then_some(()));
    assert_eq!(space.root(), disks::top(tree.root()));
    assert_eq!(space.folder(), space.root());
}

#[test]
fn shares_are_said_in_whole_numbers() {
    assert_eq!(
        [0.0, 0.004, 0.01, 0.255, 1.0].map(percent),
        ["", "<1%", "1%", "26%", "100%"]
    );
}
