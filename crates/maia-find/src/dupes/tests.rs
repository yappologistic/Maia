use super::*;
use crate::testing::{Tree, slashed, until};

const NOW: i64 = 1_800_000_000;

fn all(tree: &Tree) -> Duplicates {
    let mut found = Duplicates::start(tree.root().to_path_buf(), Wake::none());
    until(|| {
        found.poll();
        found.done().then_some(())
    });
    found
}

fn names(tree: &Tree, set: &Set) -> Vec<String> {
    let relative = |copy: &Copy| slashed(crate::project::relative(&copy.path, tree.root()));
    set.files.iter().map(relative).collect()
}

/// A photo with two copies, a file nearly like it, and small ones.
fn tree() -> Tree {
    let tree = Tree::new();
    let photo = vec![7_u8; 300_000];
    for path in [
        "Pictures/beach.jpg",
        "Downloads/IMG_2041.jpg",
        "Downloads/beach (1).jpg",
    ] {
        tree.file(path, &photo);
        tree.written(path, NOW);
    }
    tree.written("Pictures/beach.jpg", NOW - 86_400);
    let mut other = photo;
    other[150_000] = 8;
    tree.file("Downloads/almost.jpg", other);
    for (path, text) in [
        ("notes.txt", "same words\n"),
        ("Documents/notes copy.txt", "same words\n"),
        ("Documents/other.txt", "else words\n"),
        ("empty-a", ""),
        ("empty-b", ""),
        (".cache/notes.txt", "same words\n"),
        ("web/package.json", "{}\n"),
        ("web/node_modules/x/notes.txt", "same words\n"),
    ] {
        tree.file(path, text);
        if !text.is_empty() {
            tree.written(path, NOW);
        }
    }
    std::fs::hard_link(
        tree.path("Documents/other.txt"),
        tree.path("Documents/linked.txt"),
    )
    .unwrap();
    tree.link("notes.txt", "link.txt");
    tree
}

#[test]
fn copies_are_found_by_what_is_in_them() {
    let tree = tree();
    let found = all(&tree);
    let sets: Vec<Vec<String>> = found.sets.iter().map(|set| names(&tree, set)).collect();
    assert_eq!(
        sets,
        [
            vec![
                "Pictures/beach.jpg",
                "Downloads/IMG_2041.jpg",
                "Downloads/beach (1).jpg"
            ],
            vec!["notes.txt", "Documents/notes copy.txt"],
        ],
        "the oldest first, then the shorter path"
    );
    assert_eq!(
        (found.sets[0].size, found.sets[0].spare()),
        (300_000, 600_000)
    );
    assert_eq!(
        found.status(),
        "2 sets of duplicates; 600 KB could be freed"
    );
    assert_eq!(found.progress().compared, found.progress().to_compare);
    // Hidden files are left alone, and so is what is no file.
    tree.file(".notes.txt", "same words\n");
    maia_testkit::pipe(&tree.path("pipe"));
    assert_eq!(all(&tree).sets, found.sets);
}

#[test]
fn a_file_with_another_name_frees_nothing() {
    let tree = Tree::new();
    for path in ["a", "bb"] {
        tree.file(path, "the same");
        tree.written(path, NOW);
    }
    tree.folder(".kept");
    std::fs::hard_link(tree.path("bb"), tree.path(".kept/other")).unwrap();
    let found = all(&tree);
    assert_eq!(names(&tree, &found.sets[0]), ["a", "bb"]);
    assert_eq!(found.sets[0].spare(), 0);
}

#[test]
fn checking_never_takes_every_copy() {
    let tree = tree();
    let mut found = all(&tree);
    found.toggle_extras();
    assert_eq!(found.checked.len(), 3);
    assert_eq!(found.checked_size(), 600_011);
    assert_eq!(found.refusal(), None);
    found.toggle(&tree.path("notes.txt"));
    let refusal = "Every copy is checked in 1 set: leave one of each unchecked";
    assert_eq!(found.refusal().as_deref(), Some(refusal));
    found.toggle(&tree.path("notes.txt"));
    found.toggle_extras();
    assert_eq!(found.checked.len(), 0);
}

#[test]
fn a_copy_is_compared_again_before_it_goes() {
    let tree = tree();
    let mut found = all(&tree);
    found.toggle_extras();
    // The same length and the same times, so only the bytes tell.
    let mut changed = vec![7_u8; 300_000];
    changed[299_000] = 1;
    tree.file("Downloads/IMG_2041.jpg", changed);
    tree.written("Downloads/IMG_2041.jpg", NOW);
    std::fs::remove_file(tree.path("Documents/notes copy.txt")).unwrap();
    tree.link("../notes.txt", "Documents/notes copy.txt");
    let checked = check(&found.chosen(), &Cancel::new());
    assert_eq!(checked.ready, [tree.path("Downloads/beach (1).jpg")]);
    let left: Vec<_> = checked.left.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(
        left,
        [
            tree.path("Downloads/IMG_2041.jpg"),
            tree.path("Documents/notes copy.txt")
        ]
    );
    assert_eq!(checked.left[0].1, "It is no longer the same");

    let same = Pick {
        give_up: vec![tree.path("Documents/linked.txt")],
        keep: vec![tree.path("Documents/other.txt")],
    };
    assert_eq!(
        check(&[same], &Cancel::new()).ready,
        Vec::<PathBuf>::new(),
        "one file, two names"
    );
    let none_kept = Pick {
        give_up: vec![tree.path("notes.txt")],
        keep: Vec::new(),
    };
    assert_eq!(
        check(&[none_kept], &Cancel::new()).ready,
        Vec::<PathBuf>::new()
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(check(&found.chosen(), &cancel).ready, Vec::<PathBuf>::new());
}

#[test]
fn many_sets_come_biggest_first_and_the_same_each_time() {
    let tree = Tree::new();
    for n in 0..1500 {
        for copy in ["a", "bb"] {
            let path = format!("{copy}/{n}");
            tree.file(&path, format!("{n:0width$}", width = 10 + n / 3));
            tree.written(&path, NOW);
        }
    }
    let first = all(&tree);
    assert_eq!(first.sets.len(), 1500);
    assert!(
        first
            .sets
            .is_sorted_by_key(|set| std::cmp::Reverse(set.size))
    );
    assert!(
        first
            .sets
            .iter()
            .all(|set| set.files[0].path.starts_with(tree.path("a")))
    );
    assert_eq!(all(&tree).sets, first.sets);
}

#[test]
fn a_file_written_to_meanwhile_is_noticed() {
    let tree = Tree::new();
    let path = tree.file("a", "some words");
    let file = std::fs::File::open(&path).unwrap();
    let before = find::settled(&file, &Cancel::new()).unwrap();
    assert!(find::stayed(&file, &before));
    // The time is set back, as some programs do: the time of the change itself can't be.
    std::fs::write(&path, "same words").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(before.modified)
        .unwrap();
    assert!(!find::stayed(&file, &before));
}

#[test]
fn numbers_that_differ_in_their_upper_half_are_told_apart() {
    let number = |high: u128, low: u128| find::short(high << 64 | low);
    assert_eq!(number(0, 7), 7);
    assert_ne!(number(1, 7), number(2, 7));
    assert_ne!(number(5, 3), number(3, 5));
}
