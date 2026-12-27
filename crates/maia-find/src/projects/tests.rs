use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use maia_base::tool::Tools;

use super::*;
use crate::project::relative;
use crate::testing::{Tree, slashed, top, until};

const MAIN: &str = "ref: refs/heads/main\n";

fn repository(tree: &Tree, path: &str, head: &str) {
    tree.file(&format!("{path}/.git/HEAD"), head);
    tree.file(&format!("{path}/.git/index"), "");
}

fn home() -> Tree {
    let tree = Tree::new();
    let commit = "3f2a9c41d7e8b0a1c2d3e4f5a6b7c8d9e0f1a2b3\n";
    repository(&tree, "Code/maia", MAIN);
    repository(&tree, "Work/client/site", commit);
    repository(&tree, "Code/maia/vendor/lib", MAIN);
    repository(&tree, ".hidden/secret", MAIN);
    tree.file("web/package.json", "{}\n");
    repository(&tree, "web/node_modules/pkg", MAIN);
    repository(&tree, "a/b/c/d/e/f/deep", MAIN);
    repository(
        &tree,
        "src/github.com/ana/tool",
        "ref: refs/heads/fix/menu\n",
    );
    // A second work tree: its .git is a file that names the folder of its own data.
    let spike = "Code/maia/.git/worktrees/spike";
    tree.file(&format!("{spike}/HEAD"), "ref: refs/heads/spike\n");
    let named = format!("gitdir: {}\n", tree.path(spike).display());
    tree.file("Code/spike/.git", named);
    tree.link(tree.path("Code"), "Code link");
    tree
}

fn wrote(path: &Path, ago: u64) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(ago))
        .unwrap();
}

fn names<'a>(projects: impl IntoIterator<Item = &'a Project>) -> Vec<&'a str> {
    projects.into_iter().map(|project| &*project.name).collect()
}

fn shown(list: &Projects) -> Vec<&str> {
    names((0..list.count()).filter_map(|row| list.row(row)))
}

/// Activity: the site is the newest, then maia, the tool and the spike.
fn ages(tree: &Tree) {
    for (path, ago) in [
        ("Work/client/site", 60),
        ("Code/maia", 3600),
        ("src/github.com/ana/tool", 86_400),
    ] {
        wrote(&tree.path(path).join(".git/HEAD"), ago);
        wrote(&tree.path(path).join(".git/index"), ago);
    }
    wrote(
        &tree.path("Code/maia/.git/worktrees/spike/HEAD"),
        7 * 86_400,
    );
}

#[test]
fn repositories_are_found_with_their_branches() {
    let tree = home();
    let found = find(tree.root(), &Cancel::new());
    let paths: Vec<String> = found
        .iter()
        .map(|path| slashed(relative(path, tree.root())))
        .collect();
    assert_eq!(
        paths,
        [
            "Code/maia",
            "Code/spike",
            "Work/client/site",
            "src/github.com/ana/tool"
        ]
    );
    let branches: Vec<String> = found
        .iter()
        .map(|path| read(path).unwrap().branch)
        .collect();
    assert_eq!(branches, ["main", "spike", "3f2a9c4", "fix/menu"]);
    assert_eq!(read(&tree.path("web")), None);
    // Settings kept in git make a home folder one, and hide nothing below it.
    tree.folder(".git");
    assert_eq!(find(tree.root(), &Cancel::new()).len(), 5);
}

#[test]
fn the_ones_visited_last_come_first() {
    let tree = home();
    ages(&tree);
    repository(&tree, "Code/maia/vendor/lib", MAIN);
    wrote(&tree.path("Code/maia/vendor/lib/.git/index"), 90 * 86_400);
    wrote(&tree.path("Code/maia/vendor/lib/.git/HEAD"), 90 * 86_400);
    let mut found = find(tree.root(), &Cancel::new());
    found.push(tree.path("Code/maia/vendor/lib"));
    let all: Vec<Project> = found.iter().filter_map(|root| read(root)).collect();
    let by_activity = rank(all.clone(), &[]);
    assert_eq!(
        names(&by_activity),
        ["site", "maia", "tool", "spike", "lib"]
    );
    let recent = [
        "src/github.com/ana/tool/src",
        "Documents",
        "Code/maia/vendor/lib/x",
        "Code/maia",
        "src/github.com",
    ];
    let recent = recent.map(|path| tree.path(path));
    assert_eq!(
        names(&rank(all, &recent)),
        ["tool", "lib", "maia", "site", "spike"]
    );
}

#[test]
fn the_list_is_there_at_once_the_next_time() {
    let tree = home();
    ages(&tree);
    let place = Place {
        home: tree.root().to_path_buf(),
        cache: tree.path("cache/maia/projects.txt"),
        recent: vec![tree.path("Code/maia/src")],
    };
    let mut list = Projects::start(place.clone(), None, Wake::none());
    assert!(!list.is_done());
    until(|| {
        list.poll();
        list.is_done().then_some(())
    });
    assert_eq!(shown(&list), ["maia", "site", "tool", "spike"]);
    list.ask("github");
    assert_eq!(shown(&list), ["tool"], "a folder above it");
    let above = tree.root().file_name().unwrap();
    list.ask(above.to_str().unwrap());
    assert_eq!(list.count(), 0, "all are in the home folder");
    list.ask("zzz");
    assert_eq!(
        (list.count(), list.empty_note()),
        (0, "No project by that name")
    );
    assert_eq!(find::kept(&place.cache).len(), 4);
    // One is gone since, which the file does not know.
    std::fs::remove_dir_all(tree.path("Work")).unwrap();
    let mut list = Projects::start(place, None, Wake::none());
    until(|| list.poll().then_some(()));
    assert_eq!(shown(&list), ["maia", "tool", "spike"]);
    // As long as it looks, the one that is missing may turn up.
    list.done = false;
    list.ask("zzz");
    assert_eq!(list.empty_note(), "No project by that name so far");
    list.ask("");
    list.only_unsaved(true);
    assert_eq!(list.empty_note(), "Nothing unsaved so far");
    list.done = true;
    let note = list.empty_note();
    assert!(
        note.contains("git could not say"),
        "no git was there: {note}"
    );
    let whole = Path::new(&top()).join("a");
    tree.file("odd", format!("relative\n\n{}\n", whole.display()));
    assert_eq!(find::kept(&tree.path("odd")), [whole]);
}

#[test]
fn only_the_unsaved_are_shown_once_git_has_said_so() {
    let tree = home();
    ages(&tree);
    let place = Place {
        home: tree.root().to_path_buf(),
        cache: tree.path("cache"),
        recent: Vec::new(),
    };
    let git: Git = Arc::new(|root, _, _| match root.file_name().unwrap().to_str() {
        Some("tool") => Ok(b"? new\0".to_vec()),
        Some("maia") => Err(io::ErrorKind::TimedOut.into()),
        _ => Ok(b"# branch.oid 1\0".to_vec()),
    });
    let mut list = Projects::start(place, Some(git), Wake::none());
    until(|| {
        list.poll();
        list.is_done().then_some(())
    });
    list.on_screen(0..1);
    let site = list.row(0).unwrap().clone();
    until(|| {
        list.poll();
        (list.said(&site) == Some(Asked::Said(Unsaved::default()))).then_some(())
    });
    assert_eq!(list.said(list.row(2).unwrap()), None, "not on screen");
    list.only_unsaved(true);
    assert_eq!(
        (list.checking(), list.empty_note()),
        (3, "Nothing unsaved so far")
    );
    until(|| {
        list.poll();
        (list.checking() == 0).then_some(())
    });
    assert_eq!(shown(&list), ["tool"]);
    list.only_unsaved(false);
    assert_eq!(list.count(), 4);
}

fn git(folder: &Path, args: &[&str]) {
    let done = Tools::system()
        .tool("git")
        .unwrap()
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .arg("-C")
        .arg(folder)
        .args(args)
        .run()
        .unwrap();
    assert!(done.ok(), "{args:?}: {done:?}");
}

#[test]
fn what_is_unsaved_is_asked_of_git() {
    if !maia_testkit::needs(&["git"]) {
        return;
    }
    let tree = Tree::new();
    let asked: Git = Arc::new(|at, args, _| {
        let git = Tools::system().tool("git")?.arg("-C").arg(at);
        git.args(args).run()?.or_complaint()
    });
    let of = |path: &Path| unsaved(path, &asked, &Cancel::new());
    let (server, here) = (tree.folder("server.git"), tree.folder("work"));
    git(&server, &["init", "-q", "--bare"]);
    git(&here, &["init", "-q"]);
    tree.file("work/README", "hello\n");
    git(&here, &["add", "."]);
    git(&here, &["commit", "-q", "-m", "first"]);
    git(
        &here,
        &["remote", "add", "origin", server.to_str().unwrap()],
    );
    git(&here, &["push", "-q", "-u", "origin", "main"]);
    let clean = Unsaved {
        upstream: true,
        ..Unsaved::default()
    };
    assert_eq!(of(&here), Some(clean));
    assert!(!clean.any());
    tree.file("work/new.txt", "x\n");
    tree.file("work/README", "hello again\n");
    git(&here, &["add", "README"]);
    assert_eq!(
        of(&here),
        Some(Unsaved {
            changed: 2,
            ..clean
        })
    );
    git(&here, &["stash", "-q", "-u"]);
    let stashed = Unsaved {
        stashes: 1,
        ..clean
    };
    assert_eq!(of(&here), Some(stashed));
    assert!(stashed.any());
    let other = tree.path("other");
    git(&here, &["worktree", "add", "-q", other.to_str().unwrap()]);
    assert_eq!(of(&other).unwrap().stashes, 1, "shared by the work trees");
    git(&here, &["stash", "pop", "-q"]);
    git(&here, &["commit", "-q", "-a", "-m", "second"]);
    let not_pushed = Unsaved {
        ahead: 1,
        changed: 1,
        ..clean
    };
    assert_eq!(of(&here), Some(not_pushed));
    assert_eq!(of(&tree.path("nowhere")), None);
    // The old path of a renamed file is not a second change.
    let renamed = b"# branch.upstream origin/main\0# branch.ab +3 -2\x002 R. N... 100644 100644 100644 aa bb R100 new name.txt\0old name.txt\0? scratch\0";
    let read = Unsaved {
        changed: 2,
        ahead: 3,
        behind: 2,
        stashes: 0,
        upstream: true,
    };
    assert_eq!(Unsaved::from_status(renamed), read);
}
