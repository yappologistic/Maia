use super::*;
use crate::facts;
use crate::listing::{About, Builder};
use crate::look::{Folders, SortKey};
use crate::query::parse;
use crate::stats::Total;

const DAY: i64 = 86_400;
const ROOT: &str = if cfg!(windows) { r"C:\r" } else { "/r" };

/// Noon.
fn now() -> i64 {
    maia_base::time::from_local(2026, 10, 14, 12, 0, 0).unwrap()
}

struct Sample;

impl Facts for Sample {
    fn total(&self, path: facts::Path<'_>) -> Option<Total> {
        path().ends_with("docs").then_some(Total {
            size: 50,
            files: 2,
            folders: 1,
            away: 0,
        })
    }
    fn leading_tag(&self, path: facts::Path<'_>) -> Option<String> {
        match path().file_name()?.to_str()? {
            "a2.txt" => Some("work".into()),
            "a10.txt" => Some("Blue".into()),
            _ => None,
        }
    }
    fn short_type_name(&self, item: &Item<'_>) -> String {
        if item.is_folder() {
            "Folder".into()
        } else {
            format!("{:?}", item.kind())
        }
    }
    fn type_name(&self, item: &Item<'_>) -> String {
        self.short_type_name(item)
    }
}

/// A folder with `docs/{deep/{note.txt},read.md}`, `src/{main.rs}` and some files.
fn ask() -> Ask {
    let mut listing = Listing::new(Path::new(ROOT));
    let file =
        |size, days: i64| About::made_up(false, size, Some((now() - days * DAY) * 1_000_000_000));
    let folder = About::made_up(true, 0, Some(0));
    let mut builder = Builder::top();
    builder.item(b"a10.txt", &file(10, 0));
    builder.item(b"src", &folder);
    builder.item(b"A2.TXT~", &file(1, 0));
    builder.item(b"a2.txt", &file(900, 1));
    let hidden = About {
        hidden: true,
        ..file(1, 1)
    };
    builder.item(b".hidden", &hidden);
    builder.item(b"docs", &folder);
    builder.item(b"b.jpg", &file(40, 400));
    listing.push(builder.finish());
    for (folder_name, items) in [
        ("docs", vec![("read.md", false), ("deep", true)]),
        ("src", vec![("main.rs", false)]),
        ("docs/deep", vec![("note.txt", false)]),
    ] {
        builder.folder(Path::new(folder_name), false);
        for (name, is_folder) in items {
            builder.item(
                name.as_bytes(),
                &if is_folder { folder } else { file(3, 3) },
            );
        }
        listing.push(builder.finish());
    }
    Ask {
        facts: Arc::new(Sample),
        now: now(),
        ..Ask::new(listing)
    }
}

fn view(ask: &Ask) -> View {
    build(ask, &Cancel::new()).unwrap()
}

/// The lines as they are listed, groups in brackets and dimmed folders in braces.
fn lines(ask: &Ask) -> Vec<String> {
    let view = view(ask);
    let lines = (0..view.rows()).map(|row| match view.row(row).unwrap() {
        Row::Group(at) => format!("[{} {}]", view.groups[at].label, view.groups[at].count),
        Row::Item(id) => {
            let place = view.place(id).unwrap();
            assert_eq!((view.items[place], view.row_of(place)), (id, row));
            let name = ask.listing.item(id).unwrap().text().into_owned();
            if view.dimmed.has(id) {
                format!("{{{name}}}")
            } else {
                name
            }
        }
    });
    let lines = lines.collect();
    assert_eq!(view.row(view.rows()), None);
    lines
}

fn sorted(key: SortKey, desc: bool) -> Vec<String> {
    let mut ask = ask();
    (ask.settings.sort, ask.settings.desc) = (key, desc);
    lines(&ask)
}

fn grouped(by: GroupBy) -> Vec<String> {
    let mut ask = ask();
    ask.settings.group = by;
    lines(&ask)
}

fn paths(names: &[&str]) -> Arc<HashSet<PathBuf>> {
    Arc::new(
        names
            .iter()
            .map(|name| Path::new(ROOT).join(name))
            .collect(),
    )
}

fn filter(text: &str) -> Arc<Filter> {
    Arc::new(parse(text, now(), &|_| Vec::new()))
}

#[test]
fn folders_come_first_and_numbers_count() {
    let mut ask = ask();
    assert_eq!(lines(&ask), ["docs", "src", "a2.txt", "a10.txt", "b.jpg"]);
    let shown = view(&ask);
    assert_eq!(
        shown.shown,
        Count {
            folders: 2,
            files: 3,
            bytes: 950
        }
    );
    assert_eq!((shown.all.files, shown.hidden), (5, 2));
    ask.folders = Folders::Last;
    ask.show_hidden = true;
    ask.show_system = true;
    let all = [
        ".hidden", "a2.txt", "A2.TXT~", "a10.txt", "b.jpg", "docs", "src",
    ];
    assert_eq!(lines(&ask), all);
    (ask.folders, ask.show_hidden, ask.show_system) = (Folders::Among, false, false);
    assert_eq!(lines(&ask), ["a2.txt", "a10.txt", "b.jpg", "docs", "src"]);
    ask.settings.desc = true;
    assert_eq!(lines(&ask), ["src", "docs", "b.jpg", "a10.txt", "a2.txt"]);
}

/// By name: a chosen order, and one the other way round, go by what was asked for.
#[test]
fn drives_with_letters_are_in_the_order_of_their_letters() {
    let mut listing = Listing::new(Path::new("maia:computer"));
    let mut builder = Builder::top();
    for (name, path, size) in [
        ("Temp (D:)", r"D:\", 3),
        ("Windows (C:)", r"C:\", 2),
        ("Attic", r"\\far\attic", 0),
        ("Films (a:)", "a:", 1),
        ("Backup", "/run/media/backup", 0),
    ] {
        builder.placed(
            name,
            path.into(),
            &About::made_up(true, size, Some(size as i64)),
        );
    }
    listing.push(builder.finish());
    let ask = Ask { listing, ..ask() };
    let by = |key, desc| {
        let mut ask = ask.clone();
        ask.settings.sort = key;
        ask.settings.desc = desc;
        lines(&ask)
    };
    let mut order = ["Films (a:)", "Windows (C:)", "Temp (D:)", "Attic", "Backup"];
    assert_eq!(by(SortKey::Name, false), order);
    order.reverse();
    assert_eq!(by(SortKey::Name, true), order);
    assert_eq!(
        by(SortKey::Modified, true)[..2],
        ["Temp (D:)", "Windows (C:)"]
    );
}

#[test]
fn every_order_goes_both_ways() {
    assert_eq!(
        sorted(SortKey::Name, true),
        ["src", "docs", "b.jpg", "a10.txt", "a2.txt"]
    );
    assert_eq!(
        sorted(SortKey::Size, true),
        ["docs", "src", "a2.txt", "b.jpg", "a10.txt"]
    );
    assert_eq!(
        sorted(SortKey::Modified, true),
        ["src", "docs", "a10.txt", "a2.txt", "b.jpg"]
    );
    assert_eq!(
        sorted(SortKey::Folders, true),
        ["docs", "src", "b.jpg", "a10.txt", "a2.txt"]
    );
    assert_eq!(
        sorted(SortKey::Type, false),
        ["docs", "src", "b.jpg", "a2.txt", "a10.txt"]
    );
    // Without a tag last, whichever way round.
    assert_eq!(
        sorted(SortKey::Tags, false),
        ["docs", "src", "a10.txt", "a2.txt", "b.jpg"]
    );
    assert_eq!(
        sorted(SortKey::Tags, true),
        ["src", "docs", "a2.txt", "a10.txt", "b.jpg"]
    );
}

#[test]
fn pinned_comes_before_recent_and_recent_before_folders() {
    let mut ask = ask();
    ask.pinned = paths(&["b.jpg"]);
    ask.recent = paths(&["a10.txt"]);
    assert_eq!(lines(&ask), ["b.jpg", "a10.txt", "docs", "src", "a2.txt"]);
    ask.settings.desc = true;
    assert_eq!(lines(&ask), ["b.jpg", "a10.txt", "src", "docs", "a2.txt"]);
}

#[test]
fn groups_have_headings_and_fold() {
    assert_eq!(
        grouped(GroupBy::Modified),
        [
            "[Today 1]",
            "a10.txt",
            "[Yesterday 1]",
            "a2.txt",
            "[Last year 1]",
            "b.jpg",
            "[Older 2]",
            "docs",
            "src"
        ]
    );
    assert_eq!(
        grouped(GroupBy::Size),
        [
            "[Folders 2]",
            "docs",
            "src",
            "[Tiny (< 16 KB) 3]",
            "a2.txt",
            "a10.txt",
            "b.jpg"
        ]
    );
    assert_eq!(
        grouped(GroupBy::Tag),
        [
            "[Blue 1]",
            "a10.txt",
            "[work 1]",
            "a2.txt",
            "[No tags 3]",
            "docs",
            "src",
            "b.jpg"
        ]
    );
    assert_eq!(
        grouped(GroupBy::TotalItems),
        [
            "[1 – 9 items 1]",
            "docs",
            "[Not counted yet 1]",
            "src",
            "[Files 3]",
            "a2.txt",
            "a10.txt",
            "b.jpg"
        ]
    );
    assert_eq!(grouped(GroupBy::Usage)[..2], ["[Over half 1]", "a2.txt"]);
    let mut ask = ask();
    ask.settings.group = GroupBy::Name;
    ask.closed = Arc::new(HashSet::from(["A – H".to_owned()]));
    assert_eq!(lines(&ask), ["[A – H 4]", "[Q – Z 1]", "src"]);
    assert_eq!(view(&ask).shown.folders, 1);
    ask.settings.desc = true;
    assert_eq!(lines(&ask), ["[Q – Z 1]", "src", "[A – H 4]"]);
}

#[test]
fn a_filter_ranks_and_a_smart_folder_does_until_words_are_typed() {
    let mut ask = ask();
    ask.shape = Shape::Flat;
    assert_eq!(
        lines(&ask),
        [
            "a2.txt", "a10.txt", "b.jpg", "main.rs", "note.txt", "read.md"
        ]
    );
    ask.filter = filter("ma");
    assert_eq!(lines(&ask), ["main.rs"]);
    ask.filter = filter("r");
    assert_eq!(lines(&ask)[0], "read.md");
    ask.filter = filter("ext:txt,md");
    ask.rank = Some(filter("read"));
    assert_eq!(lines(&ask)[0], "read.md");
    ask.filter = filter("no");
    assert_eq!(lines(&ask), ["note.txt"]);
}

#[test]
fn limits_apply_to_every_shape() {
    let mut ask = ask();
    ask.shape = Shape::Found;
    ask.without = Some(paths(&["docs"]));
    assert_eq!(
        lines(&ask),
        ["src", "a2.txt", "a10.txt", "b.jpg", "main.rs"]
    );
    ask.only = Some(paths(&["src", "src/main.rs", "docs"]));
    assert_eq!(lines(&ask), ["src", "main.rs"]);
    ask.settings.show_folders = false;
    assert_eq!(lines(&ask), ["main.rs"]);
    (ask.only, ask.without) = (None, None);
    ask.settings.only_types = vec!["Text".into()];
    assert_eq!(lines(&ask), ["a2.txt", "a10.txt", "note.txt", "read.md"]);
    ask.pick = Some(Arc::new(|item| item.name().ends_with(b"md")));
    assert_eq!(lines(&ask), ["read.md"]);
    ask.contents = Some(paths(&["a2.txt"]));
    assert_eq!(lines(&ask), [] as [String; 0]);
}

#[test]
fn a_tree_keeps_what_leads_to_a_match() {
    let mut ask = ask();
    ask.shape = Shape::Tree(paths(&["docs", "docs/deep", "src"]));
    assert_eq!(
        lines(&ask),
        [
            "docs", "deep", "note.txt", "read.md", "src", "main.rs", "a2.txt", "a10.txt", "b.jpg"
        ]
    );
    // Only the folder's own items are counted.
    assert_eq!(
        view(&ask).shown,
        Count {
            folders: 2,
            files: 3,
            bytes: 950
        }
    );
    ask.filter = filter("note");
    assert_eq!(lines(&ask), ["{docs}", "{deep}", "note.txt"]);
    ask.filter = filter("");
    ask.settings.only_types = vec!["Code".into()];
    assert_eq!(lines(&ask), ["{src}", "main.rs"]);
    ask.shape = Shape::Tree(paths(&["docs/deep"]));
    ask.settings.only_types.clear();
    assert_eq!(lines(&ask).len(), 5);
}

#[test]
fn a_big_list_is_the_same_however_many_threads_make_it() {
    let mut builder = Builder::top();
    for n in (0..60_000_u64).rev() {
        builder.item(
            format!("file {}", n * 7_919 % 60_000).as_bytes(),
            &About::made_up(false, n % 10, None),
        );
    }
    let mut listing = Listing::new(Path::new(ROOT));
    listing.push(builder.finish());
    let mut ask = Ask::new(listing);
    ask.settings.sort = SortKey::Size;
    let shown = view(&ask);
    let key = |&id: &u32| {
        let item = ask.listing.item(id).unwrap();
        (
            item.size(),
            item.text().split_at(5).1.parse::<u32>().unwrap(),
        )
    };
    assert_eq!(shown.items.len(), 60_000);
    assert!(shown.items.iter().map(key).is_sorted());
    // One still being read stays in the order it comes.
    ask.partial = true;
    assert!(view(&ask).items.iter().is_sorted());
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(build(&ask, &cancel).is_none());
}

#[test]
fn types_are_offered_by_how_common_they_are() {
    let ask = ask();
    let types: Vec<_> = types(&ask)
        .into_iter()
        .map(|(label, count, _)| (label, count))
        .collect();
    assert_eq!(types[0], ("Text".into(), 4));
    assert_eq!(types[1], ("Folder".into(), 3));
}
