use super::*;
use maia_testkit::{TempFolder, hide, link};
use std::fs;
use std::path::MAIN_SEPARATOR;

struct Tree(TempFolder);

impl Tree {
    fn new() -> Self {
        Self(TempFolder::new())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn file(&self, path: &str) {
        let path = self.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }
}

fn files(root: &Path, options: &Options) -> Vec<String> {
    let found = walk(
        root,
        options,
        &Cancel::new(),
        (),
        |folder, (), found: &mut Vec<String>| {
            for index in 0..folder.names.len() {
                if folder.names.what(index) != Kind::Folder {
                    let name = String::from_utf8_lossy(folder.names.name(index)).into_owned();
                    let path = folder.below_root().join(name).display().to_string();
                    found.push(path.replace(MAIN_SEPARATOR, "/"));
                }
            }
        },
    );
    let mut found = found.unwrap().concat();
    found.sort();
    found
}

#[test]
fn it_finds_each_file_once_with_any_number_of_threads() {
    let tree = Tree::new();
    let mut made = Vec::new();
    for a in 0..12 {
        for b in 0..12 {
            for c in 0..3 {
                let path = format!("d{a:02}/e{b:02}/f{c}");
                tree.file(&path);
                made.push(path);
            }
        }
    }
    for threads in [1, 2, 7] {
        assert_eq!(
            files(
                tree.path(),
                &Options {
                    threads,
                    ..Options::default()
                }
            ),
            made
        );
    }
}

#[test]
fn links_are_named_and_not_followed() {
    let tree = Tree::new();
    tree.file("a/x");
    if !link(tree.path(), &tree.path().join("a/round")) {
        return;
    }
    assert_eq!(files(tree.path(), &Options::default()), ["a/round", "a/x"]);
    // The root itself may be one.
    let way = tree.path().join("way");
    assert!(link("a", &way));
    assert_eq!(files(&way, &Options::default()), ["round", "x"]);
}

#[test]
fn hidden_and_skipped_folders_are_not_entered() {
    let tree = Tree::new();
    for path in [".git/x", "a/b/x", "a/c/x", ".top"] {
        tree.file(path);
    }
    hide(&tree.path().join(".git"));
    let shown = Options {
        hidden: false,
        ..Options::default()
    };
    assert_eq!(files(tree.path(), &shown), [".top", "a/b/x", "a/c/x"]);
    let found = walk(
        tree.path(),
        &shown,
        &Cancel::new(),
        (),
        |folder, (), found: &mut Vec<PathBuf>| {
            found.push(folder.below_root().to_path_buf());
            for index in 0..folder.names.len() {
                if folder.names.name(index) == b"b" {
                    folder.skip(index);
                }
            }
        },
    );
    let mut found = found.unwrap().concat();
    found.sort();
    assert_eq!(found, [Path::new(""), Path::new("a"), Path::new("a/c")]);
}

#[test]
fn what_a_folder_says_reaches_the_ones_below_it_only() {
    let tree = Tree::new();
    for path in ["a/b/c/x", "d/x"] {
        tree.file(path);
    }
    let said = walk(
        tree.path(),
        &Options::default(),
        &Cancel::new(),
        String::new(),
        |folder, above: &String, said: &mut Vec<String>| {
            let name = folder
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let below = if folder.depth == 0 {
                String::new()
            } else {
                format!("{above}>{name}")
            };
            said.push(below.clone());
            below
        },
    );
    let mut said = said.unwrap().concat();
    said.sort();
    assert_eq!(said, ["", ">a", ">a>b", ">a>b>c", ">d"]);
}

#[test]
fn a_cancelled_or_broken_walk_ends() {
    let tree = Tree::new();
    for n in 0..50 {
        tree.file(&format!("a{n}/b/x"));
    }
    let cancel = Cancel::new();
    let seen = AtomicUsize::new(0);
    walk(
        tree.path(),
        &Options::default(),
        &cancel,
        (),
        |_, (), (): &mut ()| {
            if seen.fetch_add(1, Ordering::SeqCst) == 3 {
                cancel.cancel();
            }
        },
    )
    .unwrap();
    assert!(seen.load(Ordering::SeqCst) < 20);
    assert!(
        walk(
            &tree.path().join("no"),
            &Options::default(),
            &Cancel::new(),
            (),
            |_, (), (): &mut ()| {}
        )
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn a_folder_without_permission_is_left_out() {
    use std::os::unix::fs::PermissionsExt;
    let tree = Tree::new();
    tree.file("a/x");
    tree.file("b/x");
    fs::set_permissions(tree.path().join("a"), fs::Permissions::from_mode(0o0)).unwrap();
    let found = files(tree.path(), &Options::default());
    fs::set_permissions(tree.path().join("a"), fs::Permissions::from_mode(0o755)).unwrap();
    // Root may read anything, so only the other folder is certain.
    assert!(found.contains(&"b/x".to_owned()));
}
