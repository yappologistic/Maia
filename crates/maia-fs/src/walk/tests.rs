use super::*;
use std::fs;

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("maia-walk-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, path: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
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
                if folder.names.what(index) != FileType::Directory {
                    let name = String::from_utf8_lossy(folder.names.name(index)).into_owned();
                    found.push(folder.below_root().join(name).display().to_string());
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
    let tree = Tree::new("all");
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
                &tree.0,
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
    let tree = Tree::new("links");
    tree.file("a/x");
    std::os::unix::fs::symlink(&tree.0, tree.0.join("a/round")).unwrap();
    assert_eq!(files(&tree.0, &Options::default()), ["a/round", "a/x"]);
    // The root itself may be one.
    let link = tree.0.join("way");
    std::os::unix::fs::symlink("a", &link).unwrap();
    assert_eq!(files(&link, &Options::default()), ["round", "x"]);
}

#[test]
fn hidden_and_skipped_folders_are_not_entered() {
    let tree = Tree::new("skip");
    for path in [".git/x", "a/b/x", "a/c/x", ".top"] {
        tree.file(path);
    }
    let shown = Options {
        hidden: false,
        ..Options::default()
    };
    assert_eq!(files(&tree.0, &shown), [".top", "a/b/x", "a/c/x"]);
    let found = walk(
        &tree.0,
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
    let tree = Tree::new("state");
    for path in ["a/b/c/x", "d/x"] {
        tree.file(path);
    }
    let said = walk(
        &tree.0,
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
    let tree = Tree::new("cancel");
    for n in 0..50 {
        tree.file(&format!("a{n}/b/x"));
    }
    let cancel = Cancel::new();
    let seen = AtomicUsize::new(0);
    walk(
        &tree.0,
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
            &tree.0.join("no"),
            &Options::default(),
            &Cancel::new(),
            (),
            |_, (), (): &mut ()| {}
        )
        .is_err()
    );
}

#[test]
fn a_folder_without_permission_is_left_out() {
    use std::os::unix::fs::PermissionsExt;
    let tree = Tree::new("closed");
    tree.file("a/x");
    tree.file("b/x");
    fs::set_permissions(tree.0.join("a"), fs::Permissions::from_mode(0o0)).unwrap();
    let found = files(&tree.0, &Options::default());
    fs::set_permissions(tree.0.join("a"), fs::Permissions::from_mode(0o755)).unwrap();
    // Root may read anything, so only the other folder is certain.
    assert!(found.contains(&"b/x".to_owned()));
}
