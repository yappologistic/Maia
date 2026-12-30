//! What all searches owe the interface, which looks at one only when it is woken: a wake for
//! everything new, the end included, and no news when there is none.

use std::sync::mpsc::channel;
use std::time::Duration;

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_fs::stats::Totals;

use crate::testing::Tree;

/// Looks at what `begin` starts whenever it wakes, until `is_done`.
fn woken<T>(begin: impl FnOnce(Wake) -> T, mut is_done: impl FnMut(&mut T) -> bool) -> T {
    let (ring, bell) = channel();
    let mut search = begin(Wake::new(move || {
        let _ = ring.send(());
    }));
    while !is_done(&mut search) {
        let rung = bell.recv_timeout(Duration::from_secs(10));
        rung.expect("it ended and woke nobody");
    }
    search
}

fn tree() -> Tree {
    let tree = Tree::new();
    for (path, text) in [
        ("at/Cargo.toml", "[package]"),
        ("at/src/main.rs", "fn main() { needle() }"),
        ("at/copy/main.rs", "fn main() { needle() }"),
        ("at/target/debug/x", "x"),
        ("at/.git/HEAD", "ref: refs/heads/main"),
    ] {
        tree.file(path, text);
    }
    tree
}

#[test]
fn searches_for_names_wake() {
    let tree = tree();
    let at = || tree.path("at");
    let names = woken(
        |wake| crate::names::Names::start(tree.path("at"), wake),
        |names| !names.walking(),
    );
    assert_eq!(names.find("main", 9).len(), 2);
    let start = |wake| crate::quick::QuickOpen::start(at(), "/none".into(), None, Vec::new(), wake);
    let mut asked = false;
    let mut quick = woken(start, |quick| {
        let news = quick.poll();
        if news && !asked {
            asked = true;
            quick.ask("main");
            return false;
        }
        news && quick.rows().len() == 2
    });
    assert!(!quick.poll());
    let place = || crate::projects::Place {
        home: tree.root().to_path_buf(),
        cache: tree.path("projects"),
        recent: Vec::new(),
    };
    let start = |wake| crate::projects::Projects::start(place(), None, wake);
    let mut projects = woken(start, |projects| {
        projects.poll();
        projects.is_done()
    });
    assert!(projects.count() == 1 && !projects.poll());
    let known = tree.path("at/src").display().to_string();
    maia_testkit::stand_in(
        &tree.path("bin"),
        "zoxide",
        &format!("printf ' 3.0 %s\\n' '{known}'"),
    );
    let tools = Tools::stand_ins(&tree.path("bin"));
    let visits = std::collections::HashMap::new();
    let start = |wake| crate::jump::Jump::start(&visits, at(), 0, &tools, wake);
    let has_known = |jump: &mut crate::jump::Jump| {
        jump.poll();
        // The end is news too, and can come after the last folder.
        jump.is_done() && jump.rows().iter().any(|row| row.path == *known)
    };
    assert!(!woken(start, has_known).poll());
}

#[test]
fn searches_for_contents_wake() {
    let tree = tree();
    let place = crate::code::Place {
        folder: tree.path("at"),
        project: false,
        home: "/none".into(),
        ignore: None,
    };
    let query = crate::code::Query {
        text: "needle".into(),
        ..Default::default()
    };
    let start = |wake| crate::code::Search::start(place, &query, wake).unwrap();
    let code = woken(start, |search| search.done());
    assert_eq!(code.take().len(), 2);
    let below = crate::contents::Where::Below(tree.path("at"));
    let start = |wake| crate::contents::Search::start("needle", below, false, wake).unwrap();
    let contents = woken(start, |search| search.done());
    assert_eq!(contents.take().len(), 2);
    let start = |wake| crate::dupes::Duplicates::start(tree.path("at"), wake);
    let mut copies = woken(start, |copies| {
        copies.poll();
        copies.done()
    });
    assert!(copies.sets.len() == 1 && !copies.poll());
}

#[test]
fn searches_for_space_wake() {
    let tree = tree();
    let at = tree.path("at");
    let start = |wake| crate::builds::Scan::start(tree.path("at"), wake);
    let mut news = Vec::new();
    woken(start, |scan| {
        news.extend(scan.news().into_iter().flatten());
        scan.is_done()
    });
    assert_eq!(news.len(), 2, "the folder and its size");
    let places = crate::free_up::Places {
        home: at.clone(),
        ..Default::default()
    };
    let start =
        |wake| crate::free_up::FreeUp::start(at.clone(), || places, tree.path("days"), wake);
    let mut free = woken(start, |free| {
        free.poll();
        !free.is_looking()
    });
    assert!(free.is_ready() && !free.poll());
    free.select(0);
    assert_eq!(free.cursor(), 0);
    let books = crate::space::Books {
        growth: tree.path("growth"),
        disks: tree.path("disks"),
    };
    let start = |wake: Wake| {
        let space = crate::space::Space::start(at.clone(), books, wake.clone());
        (space, Totals::new(wake))
    };
    let (mut space, mut totals) = woken(start, |(space, totals)| {
        totals.poll();
        space.poll(Some(totals));
        !space.is_counting()
    });
    assert!(!space.poll(Some(&mut totals)));
}

#[test]
fn searches_in_the_system_wake() {
    let tree = tree();
    let what = crate::holders::What::Paths(vec![tree.path("at")]);
    let start = |wake| crate::holders::Holders::start(what, wake);
    let mut holders = woken(start, crate::holders::Holders::poll);
    assert!(!holders.poll());
    let table = tree.file("table", "");
    let start = |wake| {
        crate::versions::Versions::start(
            tree.path("at/Cargo.toml"),
            move || maia_base::mounts::written(&table),
            wake,
        )
    };
    let mut versions = woken(start, crate::versions::Versions::poll);
    assert!(!versions.poll());
}
