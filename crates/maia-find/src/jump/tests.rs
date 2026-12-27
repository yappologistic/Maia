use super::*;
use crate::testing::{Tree, slashed, top, until};

const NOW: i64 = 10_000_000;

fn visit(n: u32, ago: i64) -> Visit {
    Visit { n, at: NOW - ago }
}

#[test]
fn visits_weigh_less_with_time() {
    let weights = [10, 3600, 86_400, 604_800, -50].map(|ago| visit(3, ago).weight(NOW));
    assert_eq!(weights, [12.0, 6.0, 1.5, 0.75, 12.0]);
}

#[test]
fn the_least_used_are_forgotten() {
    let mut visits = HashMap::new();
    count(&mut visits, Path::new("/a"), NOW);
    count(&mut visits, Path::new("/a"), NOW + 5);
    assert_eq!(visits[Path::new("/a")], Visit { n: 2, at: NOW + 5 });
    for n in 0..1001 {
        for _ in 0..if n < 100 { 5 } else { 1 } {
            count(
                &mut visits,
                &PathBuf::from(format!("/f/{n}")),
                NOW - (1001 - n) * 10,
            );
        }
    }
    assert!(visits.len() <= KEEP + KEEP / 4);
    assert!((0..100).all(|n| visits.contains_key(&PathBuf::from(format!("/f/{n}")))));
    assert!(visits.contains_key(Path::new("/a")) && visits.contains_key(Path::new("/f/1000")));
}

#[test]
fn zoxides_list_is_read_as_it_prints_it() {
    let top = top();
    let list = format!(
        "  12.0 {top}usr\n   8.5 {top}with space\ngarbage\n 1.0 relative\n nan {top}x\n inf {top}y\n"
    );
    let at = |name: &str| Path::new(&top).join(name);
    assert_eq!(
        from_zoxide(list.as_bytes()),
        [(at("usr"), 12.0), (at("with space"), 8.5)]
    );
    // A name that is no text, where there can be one.
    let odd = [top.as_bytes(), b"\xff"].concat();
    let read = from_zoxide(&[b"4 ", &*odd, b"\n"].concat());
    assert_eq!(read, [(PathBuf::from(names::from_bytes(odd)), 4.0)]);
}

#[test]
fn folders_that_are_there_are_offered_by_use_and_by_letters() {
    let tree = Tree::new();
    for folder in [
        "work/maia",
        "maia-old/quay",
        "music",
        "here",
        "rare",
        "from-zoxide",
    ] {
        tree.folder(folder);
    }
    tree.file("a file", "");
    let of_zoxide = tree.path("from-zoxide");
    maia_testkit::stand_in(
        &tree.path("bin"),
        "zoxide",
        &format!(
            "[ \"$*\" = 'query --list --score' ] && printf '  9.0 %s\\n 100.0 %s\\n' '{}' '{}'",
            of_zoxide.display(),
            tree.path("work/maia").display()
        ),
    );
    let visits = [
        ("work/maia", visit(9, 10)),
        ("maia-old/quay", visit(20, 10)),
        ("music", visit(5, 10)),
        ("rare", visit(1, 10_000_000)),
        ("here", visit(500, 10)),
        ("gone", visit(50, 10)),
        ("a file", visit(50, 10)),
    ]
    .map(|(path, visit)| (tree.path(path), visit))
    .into();
    let tools = Tools::stand_ins(&tree.path("bin"));
    let mut jump = Jump::start(&visits, tree.path("here"), NOW, &tools, Wake::none());
    until(|| {
        jump.poll();
        (jump.rows().len() == 5).then_some(())
    });
    let names = |jump: &Jump| -> Vec<String> {
        let rows = jump.rows().iter();
        rows.map(|row| slashed(crate::project::relative(&row.path, tree.root())))
            .collect()
    };
    assert_eq!(
        names(&jump),
        ["work/maia", "maia-old/quay", "music", "from-zoxide", "rare"]
    );
    let levels: Vec<u8> = jump.rows().iter().map(|row| row.level).collect();
    assert_eq!(
        levels,
        [2, 2, 1, 1, 1],
        "against the most used, which is the folder shown"
    );
    // Letters that the path of no throw-away folder has in this order.
    jump.ask("quay");
    assert_eq!(names(&jump), ["maia-old/quay"]);
    let row = jump.rows()[0].clone();
    let typed: String = jump
        .typed(&row)
        .into_iter()
        .filter_map(|at| row.text.chars().nth(at))
        .collect();
    assert_eq!(typed, "quay");
    jump.ask("maia");
    assert_eq!(
        names(&jump)[0],
        "work/maia",
        "the folder's own name counts for more"
    );
    jump.ask("no such folder");
    assert_eq!(names(&jump), [""; 0]);
}

#[test]
fn a_folder_is_found_by_its_path_with_slashes() {
    let tree = Tree::new();
    let paths = ["zigzag/quay", "work/quay"].map(|path| tree.folder(path));
    let visits = paths.map(|path| (path, visit(1, 10))).into();
    let tools = Tools::stand_ins(&tree.path("bin"));
    let mut jump = Jump::start(&visits, tree.path("here"), NOW, &tools, Wake::none());
    until(|| {
        jump.poll();
        (jump.rows().len() == 2).then_some(())
    });
    jump.ask("zigzag/quay");
    let paths: Vec<_> = jump.rows().iter().map(|row| row.path.clone()).collect();
    assert_eq!(paths, [tree.path("zigzag/quay")]);
}

#[test]
fn five_steps_of_use() {
    assert_eq!(
        [1.0, 0.6, 0.59, 0.3, 0.12, 0.04, 0.0].map(level),
        [5, 5, 4, 4, 3, 2, 1]
    );
}

#[test]
fn the_end_of_the_search_is_seen_on_the_last_wake() {
    let tree = Tree::new();
    let visits = [(tree.path("gone"), visit(1, 10))].into();
    let tools = Tools::stand_ins(&tree.path("bin"));
    let (tell, woken) = channel();
    let wake = Wake::new(move || {
        let _ = tell.send(());
    });
    let mut jump = Jump::start(&visits, tree.path("here"), NOW, &tools, wake);
    assert_eq!(jump.empty_note(), "No folder like that so far");
    while !jump.done {
        woken.recv_timeout(Duration::from_secs(10)).unwrap();
        jump.poll();
    }
    assert!(jump.empty_note().contains("yet"));
}
