use super::*;
use crate::testing::{Tree, until};
use std::fmt::Write as _;

const HOME: &str = "/home/nobody";

fn open(folder: PathBuf, git: Option<Git>, recent: Vec<PathBuf>) -> QuickOpen {
    let mut quick = QuickOpen::start(folder, HOME.into(), git, recent, Wake::none());
    until(|| quick.poll().then_some(()));
    quick
}

fn rows(quick: &QuickOpen) -> Vec<String> {
    let rows = quick.rows().into_iter();
    rows.map(|path| path.display().to_string()).collect()
}

fn ask(quick: &mut QuickOpen, query: &str) -> Vec<String> {
    quick.ask(query);
    until(|| quick.poll().then_some(()));
    rows(quick)
}

fn tree(name: &str) -> Tree {
    let tree = Tree::new(name);
    for path in [
        "src/main.rs",
        "src/view/list.rs",
        "docs/main notes.md",
        "README.md",
        "node_modules/pkg/index.js",
        ".cache/x",
        "package.json",
    ] {
        tree.file(path, "");
    }
    tree
}

const FILES: [&str; 5] = [
    "README.md",
    "docs/main notes.md",
    "package.json",
    "src/main.rs",
    "src/view/list.rs",
];

#[test]
fn a_folder_without_git_is_walked_from_its_projects_top() {
    let tree = tree("quick-walk");
    let quick = open(tree.path("src/view"), None, Vec::new());
    assert_eq!(quick.root(), Some(tree.root()));
    assert_eq!(rows(&quick), FILES);
    assert_eq!(quick.count(), Some(FILES.len()));
}

#[test]
fn a_repository_is_listed_by_git() {
    let tree = tree("quick-git");
    tree.folder(".git");
    let root = tree.root().to_path_buf();
    let git: Git = Arc::new(move |at, args, _| {
        assert_eq!((at, args[0]), (&*root, "ls-files"));
        Ok(
            b"src/main.rs\0src/main.rs\0.gitignore\0new.rs\0../out\0/etc/passwd\0a/../../b\0"
                .to_vec(),
        )
    });
    let quick = open(tree.path("src"), Some(git), Vec::new());
    assert_eq!(rows(&quick), [".gitignore", "new.rs", "src/main.rs"]);
    let broken: Git = Arc::new(|_, _, _| Err(std::io::ErrorKind::NotFound.into()));
    assert_eq!(
        rows(&open(tree.path("src"), Some(broken), Vec::new())),
        FILES
    );
}

#[test]
fn letters_of_the_name_count_for_more_than_those_of_its_folders() {
    let tree = tree("quick-rank");
    let mut quick = open(tree.root().to_path_buf(), None, Vec::new());
    assert_eq!(
        ask(&mut quick, "main"),
        ["src/main.rs", "docs/main notes.md"]
    );
    assert_eq!(ask(&mut quick, " MAIN n"), ["docs/main notes.md"]);
    assert_eq!(
        ask(&mut quick, "vl"),
        ["src/view/list.rs"],
        "across folders"
    );
    assert_eq!(ask(&mut quick, "zzz"), [""; 0]);
    assert_eq!(quick.empty_note(), "No file by that name");
    quick.ask("");
    assert_eq!(rows(&quick), FILES);
}

#[test]
fn files_opened_lately_come_first() {
    let tree = tree("quick-recent");
    let recent = ["src/main.rs", "gone.rs", "../elsewhere", "package.json"];
    let recent = recent.map(|path| tree.path(path)).to_vec();
    let quick = open(tree.root().to_path_buf(), None, recent);
    let wanted = [
        "src/main.rs",
        "package.json",
        "README.md",
        "docs/main notes.md",
        "src/view/list.rs",
    ];
    assert_eq!(rows(&quick), wanted);
}

#[test]
fn typing_on_finds_what_asking_at_once_does() {
    let tree = Tree::new("quick-many");
    tree.folder(".git");
    let mut list = String::new();
    for n in 0..9_000 {
        let _ = write!(
            list,
            "crates/c{}/src/Größe_{n}.rs\0lib{}/abc-{n}.txt\0",
            n % 97,
            n % 13
        );
    }
    let git: Git = Arc::new(move |_, _, _| Ok(list.clone().into_bytes()));
    let open = || {
        open(
            tree.root().to_path_buf(),
            Some(Arc::clone(&git)),
            Vec::new(),
        )
    };
    let mut typed = open();
    for query in [
        "c",
        "cr",
        "crs",
        "crs9",
        "crs99",
        "crs",
        "gr",
        "grö",
        "größe_77",
        "ab-1",
        "ab-12",
    ] {
        let found = ask(&mut typed, query);
        assert_eq!(found, ask(&mut open(), query), "{query}");
        assert!(!found.is_empty() && found.len() <= SHOWN);
    }
}
