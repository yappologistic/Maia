use super::*;
use crate::testing::{Tree, until};
use std::fs;
use std::sync::Mutex;

/// A home folder with everything that is looked for, and a project elsewhere on the disk.
fn home() -> (Tree, Places) {
    let tree = Tree::new();
    for (path, size) in [
        ("home/proj/Cargo.toml", 1),
        ("home/proj/target/debug/maia", 40_000),
        ("home/web/package.json", 1),
        ("home/web/node_modules/left-pad/index.js", 20_000),
        ("home/.cache/thumbnails/normal/a.png", 8_000),
        ("home/.cache/pip/http/wheel", 12_000),
        ("home/.npm/_cacache/index", 6_000),
        ("home/.local/share/Trash/files/old/package.json", 2),
        ("home/.local/share/Trash/files/old/node_modules/x.js", 3_000),
        ("home/.local/share/Trash/info/old.trashinfo", 50),
        ("home/notes.txt", 4),
        ("srv/app/Cargo.toml", 1),
        ("srv/app/target/debug/x", 1),
    ] {
        tree.file(path, vec![b'x'; size]);
    }
    let home = tree.path("home");
    let places = Places {
        kept: [
            (".cache/thumbnails", What::Thumbnails),
            (".cache/pip", What::Cache("pip downloads")),
            (".npm/_cacache", What::Cache("npm downloads")),
        ]
        .map(|(path, what)| (home.join(path), what))
        .into(),
        trashes: vec![home.join(".local/share/Trash")],
        home,
    };
    (tree, places)
}

fn all(root: &Path, places: &Places) -> Vec<Found> {
    let found = Mutex::new(Vec::new());
    find(root, places, &Cancel::new(), |one| {
        found.lock().unwrap().push(one);
    });
    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn started(tree: &Tree, places: Places) -> FreeUp {
    let mut free = FreeUp::start(
        places.home.clone(),
        || places,
        tree.path("disks"),
        Wake::none(),
    );
    until(|| {
        free.poll();
        (!free.is_looking()).then_some(())
    });
    free
}

fn gone(free: &mut FreeUp) -> Going {
    free.go();
    let mut going = until(|| free.going());
    going.things.sort_by(|a, b| a.path().cmp(b.path()));
    going
}

fn paths(going: &Going) -> Vec<&Path> {
    going.things.iter().map(Meant::path).collect()
}

fn only(free: &mut FreeUp, group: Group) {
    for section in &mut free.sections {
        for part in &mut section.parts {
            part.chosen = section.group == group;
        }
    }
}

#[test]
fn what_comes_back_is_found_and_nothing_twice() {
    let (tree, places) = home();
    let got = all(&places.home, &places);
    let seen: Vec<(Group, PathBuf)> = got
        .iter()
        .map(|one| (one.group(), one.path.clone()))
        .collect();
    let want = [
        (Group::Caches, ".cache/pip"),
        (Group::Thumbnails, ".cache/thumbnails"),
        (Group::Trash, ".local/share/Trash"),
        (Group::Caches, ".npm/_cacache"),
        (Group::Builds, "proj/target"),
        (Group::Packages, "web/node_modules"),
    ];
    assert_eq!(
        seen,
        want.map(|(group, path)| (group, places.home.join(path)))
    );
    // From the top of the disk only the home folder is searched for projects.
    assert_eq!(all(tree.root(), &places), got);
    let below = |path: &str| -> Vec<PathBuf> {
        all(&tree.path(path), &places)
            .into_iter()
            .map(|one| one.path)
            .collect()
    };
    assert_eq!(below("home/proj"), [tree.path("home/proj/target")]);
    assert_eq!(below("srv"), [tree.path("srv/app/target")]);
    // In the trash itself it is the trash's, not a project's.
    assert_eq!(
        below("home/.local/share/Trash"),
        [tree.path("home/.local/share/Trash")]
    );
    assert_eq!(below("home/.local/share/Trash/files"), [] as [PathBuf; 0]);
}

#[test]
fn every_system_has_caches_of_tools() {
    let places = Places::of("home".into(), Path::new("caches"), Vec::new());
    let has = |name: &'static str| {
        let mut kept = places.kept.iter();
        kept.any(|(path, what)| {
            *what == What::Cache(name) && (path.starts_with("home") || path.starts_with("caches"))
        })
    };
    assert!(has("npm downloads") && has("pip downloads") && has("Cargo downloads"));
}

#[test]
fn a_link_is_never_a_cache() {
    let (tree, places) = home();
    fs::rename(tree.path("home/.cache/pip"), tree.path("mine")).unwrap();
    tree.link(tree.path("mine"), "home/.cache/pip");
    assert!(
        !all(&places.home, &places)
            .iter()
            .any(|one| one.path.ends_with("pip"))
    );
}

#[test]
fn output_that_may_be_someones_is_not_chosen() {
    let (tree, places) = home();
    for path in [
        "home/a/package.json",
        "home/a/dist/x",
        "home/a/build/icon.svg",
    ] {
        tree.file(path, "{}");
    }
    tree.folder("home/a/.git");
    tree.file("home/a/.git/HEAD", "ref: refs/heads/main");
    tree.file("home/a/.gitignore", "dist/\n");
    let free = started(&tree, places);
    let builds = &free.sections()[0].parts;
    let chosen = |name: &str| {
        builds
            .iter()
            .find(|part| part.found.path.ends_with(name))
            .unwrap()
            .chosen
    };
    assert!(chosen("a/dist") && chosen("proj/target"));
    assert!(!chosen("a/build"), "in the repository, so somebody's");
}

#[test]
fn what_was_chosen_goes_and_the_rest_stays() {
    let (tree, places) = home();
    let home = places.home.clone();
    let mut free = started(&tree, places);
    let chosen: Vec<(Group, bool)> = free
        .sections()
        .iter()
        .map(|section| (section.group, section.parts.iter().all(|part| part.chosen)))
        .collect();
    let want = [
        (Group::Builds, true),
        (Group::Packages, false),
        (Group::Caches, true),
        (Group::Thumbnails, true),
        (Group::Trash, false),
    ];
    assert_eq!(chosen, want);
    assert_eq!(free.chosen(), 66_000);
    assert_eq!(
        free.status(),
        format!("{} chosen of {}", say::size(66_000), say::size(89_052))
    );
    assert!(free.is_ready());
    assert_eq!(free.rows().len(), 6);
    free.select(5);
    free.open(Row::Section(2), true);
    assert_eq!(
        (free.rows().len(), free.rows()[3], free.cursor()),
        (8, Row::Part(2, 0), 2)
    );
    free.open(Row::Section(0), true);
    assert_eq!(free.rows().len(), 8, "one part has no rows");
    let texts: Vec<String> = free.sections()[2].parts.iter().map(Part::name).collect();
    assert_eq!(
        texts,
        ["pip downloads", "npm downloads"],
        "the biggest first"
    );
    assert_eq!(
        free.sections()[2].text(),
        "pip downloads, npm downloads · downloaded again when needed"
    );
    assert_eq!(free.sections()[4].text(), "1 item · gone for good");
    assert!(!free.question().contains(the_bin!()));
    free.toggle(Row::Part(2, 1));
    free.toggle(Row::Section(4));
    assert!(free.question().contains(the_bin!()));
    let going = gone(&mut free);
    let expected = [
        ".cache/pip",
        ".cache/thumbnails",
        ".local/share/Trash/files/old",
        ".local/share/Trash/info/old.trashinfo",
        "proj/target",
    ];
    assert_eq!(paths(&going), expected.map(|path| home.join(path)));
    assert_eq!((going.size, going.changed), (63_052, 0));
    let left: Vec<Group> = free
        .sections()
        .iter()
        .map(|section| section.group)
        .collect();
    assert_eq!(left, [Group::Packages, Group::Caches]);
    assert!(free.status().starts_with("Freeing ") && !free.is_ready());
    free.is_freed();
    assert_eq!(
        free.status(),
        format!("{} found, none chosen", say::size(26_000))
    );
}

#[test]
fn what_changed_since_it_was_found_stays() {
    let (tree, places) = home();
    let home = places.home.clone();
    let mut free = started(&tree, places);
    // A link in place of one, a new folder in place of another, a repository inside a third.
    fs::rename(home.join(".cache/pip"), tree.path("pip")).unwrap();
    tree.link(tree.path("pip"), "home/.cache/pip");
    fs::rename(home.join(".npm/_cacache"), tree.path("npm")).unwrap();
    tree.file("home/.npm/_cacache/mine", "new");
    tree.file("home/proj/target/.git", "gitdir: elsewhere");
    let going = gone(&mut free);
    assert_eq!(paths(&going), [home.join(".cache/thumbnails")]);
    assert_eq!((going.size, going.changed), (8_000, 3));
}

#[test]
fn what_was_thrown_away_later_stays_in_the_trash() {
    let (tree, places) = home();
    let trash = places.trashes[0].clone();
    let mut free = started(&tree, places);
    tree.file("home/.local/share/Trash/files/movie.mkv", vec![0; 50_000]);
    tree.file("home/.local/share/Trash/info/movie.mkv.trashinfo", "");
    only(&mut free, Group::Trash);
    let going = gone(&mut free);
    assert_eq!(
        paths(&going),
        [trash.join("files/old"), trash.join("info/old.trashinfo")]
    );
    assert_eq!(going.size, 3_052);
}

#[test]
fn another_thing_of_the_same_name_in_the_trash_stays() {
    let (tree, places) = home();
    let mut free = started(&tree, places);
    fs::rename(
        tree.path("home/.local/share/Trash/files/old"),
        tree.path("back"),
    )
    .unwrap();
    tree.file("home/.local/share/Trash/files/old", "another");
    only(&mut free, Group::Trash);
    let going = gone(&mut free);
    assert_eq!((going.things.len(), going.changed), (0, 1));
}

#[test]
fn an_empty_home_says_so() {
    let tree = Tree::new();
    let home = tree.folder("home");
    let trash = tree.folder("home/.local/share/Trash/files");
    let places = Places {
        trashes: vec![trash.parent().unwrap().to_path_buf()],
        home,
        ..Places::default()
    };
    let mut free = started(&tree, places);
    assert_eq!(free.status(), "Nothing here that comes back by itself");
    assert_eq!(free.rows(), [Row::Copies]);
    free.go();
    assert!(free.going().is_none() && !free.is_ready());
}
