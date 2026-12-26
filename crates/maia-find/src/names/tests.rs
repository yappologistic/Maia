use super::*;
use crate::testing::{Tree, slashed, until};

fn names(tree: &Tree) -> Names {
    let names = Names::start(tree.root().to_path_buf(), Wake::none());
    until(|| (!names.walking()).then_some(()));
    names
}

fn find(tree: &Tree, names: &Names, query: &str) -> Vec<String> {
    let relative = |found: Found| slashed(crate::project::relative(&found.path, tree.root()));
    names.find(query, 10).into_iter().map(relative).collect()
}

#[test]
fn words_are_found_in_names_and_the_folders_above() {
    let tree = Tree::new();
    for path in [
        "Notes/Read Me.md",
        "Notes/readme-old.txt",
        "Code/maia/README.md",
        "Code/maia/src/main.rs",
        "Code/maia/node_modules/readme.md",
        ".hidden/readme.md",
        "Photos/Été à Paris.jpg",
        "README",
    ] {
        tree.file(path, "");
    }
    maia_testkit::hide(&tree.path(".hidden"));
    let names = names(&tree);
    let find = |query: &str| find(&tree, &names, query);
    assert_eq!(
        find("readme"),
        ["README", "Code/maia/README.md", "Notes/readme-old.txt"]
    );
    assert_eq!(find("read me")[0], "Notes/Read Me.md");
    assert_eq!(find("me read"), find("read me"), "in any order");
    assert_eq!(find("maia main"), ["Code/maia/src/main.rs"]);
    assert_eq!(find("maia/src main"), ["Code/maia/src/main.rs"]);
    assert_eq!(
        find("maia"),
        ["Code/maia"],
        "one word at least is in the name"
    );
    assert_eq!(find("été"), ["Photos/Été à Paris.jpg"]);
    assert_eq!(find("  "), [""; 0]);
    assert_eq!(
        find("maia-find-"),
        [""; 0],
        "what is above the root does not count"
    );
    assert!(names.find("maia", 1)[0].folder);
    // The name of node_modules counts, not those in it.
    assert_eq!(names.len(), 6 + 6);
}

#[test]
fn typing_on_finds_what_asking_at_once_does() {
    let tree = Tree::new();
    let words = ["alpha", "beta", "Gamma", "al_be", "ta.ga", "x"];
    for (n, a) in words.iter().enumerate() {
        for b in words {
            for c in words {
                tree.file(&format!("{a}/{b}{n}/{c}{b}"), "");
            }
        }
    }
    let typed = names(&tree);
    let steps = [
        "a",
        "al",
        "alp",
        "alph",
        "alph b",
        "alph be",
        "alph bet",
        "lph bet",
        "alph",
        "alpha0",
        "g",
        "ga ga",
        "ga gam",
        "gam gamma",
    ];
    for query in steps {
        let fresh = names(&tree);
        assert_eq!(typed.find(query, 50), fresh.find(query, 50), "{query}");
        assert!(!fresh.find(query, 50).is_empty(), "{query}");
    }
}

#[test]
fn the_best_are_kept_when_there_are_many() {
    let tree = Tree::new();
    for n in 0..3000 {
        tree.file(&format!("d{}/file {n}.txt", n % 40), "");
    }
    tree.file("deep/in/here/file", "");
    let names = names(&tree);
    assert_eq!(names.len(), 3000 + 40 + 4);
    let found = names.find("file", 4);
    let last: Vec<_> = found
        .iter()
        .map(|found| found.path.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(last, ["file", "file 0.txt", "file 1.txt", "file 2.txt"]);
    assert_eq!(names.find("e 2999", 9).len(), 1);
    assert_eq!(names.find("file", 0), []);
}

#[test]
fn the_folders_above_are_typed_with_slashes() {
    let tree = Tree::new();
    for path in ["Code/maia/src/main.rs", "Code/maia/main.rs"] {
        tree.file(path, "");
    }
    let names = names(&tree);
    assert_eq!(
        find(&tree, &names, "maia/src main"),
        ["Code/maia/src/main.rs"]
    );
}

#[test]
fn every_name_that_is_counted_can_be_found() {
    let tree = Tree::new();
    for at in 0..40 {
        tree.file(&format!("lamp {}/lamp {at}/lamp.txt", at % 4), "");
    }
    // Asked while the folders are walked, as somebody does who types at once.
    for _ in 0..60 {
        let names = Names::start(tree.root().to_path_buf(), Wake::none());
        loop {
            let (over, counted) = (!names.walking(), names.len());
            let found = names.find("lamp", usize::MAX).len();
            assert!(found >= counted, "{found} of {counted}");
            if over {
                break;
            }
        }
        assert_eq!(names.len(), 4 + 40 + 40);
    }
}
