use super::*;
use crate::listing::{About, Builder, Listing};
use crate::stats::Total;
use maia_base::time;

const DAY: i64 = 86_400;

/// Knows the size of one folder, the tag of one file, and types by extension.
struct Sample;

impl Facts for Sample {
    fn total(&self, path: &dyn Fn() -> PathBuf) -> Option<Total> {
        path().ends_with("Projects").then_some(Total {
            size: 5_000_000_000,
            ..Total::default()
        })
    }
    fn has_tag(&self, path: &dyn Fn() -> PathBuf, tag: &str) -> bool {
        path() == Path::new("/r/notes.txt") && tag.eq_ignore_ascii_case("Work")
    }
    fn type_name(&self, item: &Item<'_>) -> String {
        format!(
            "{} image",
            String::from_utf8_lossy(item.extension()).to_uppercase()
        )
    }
    fn is_named(&self, name: &[u8]) -> bool {
        name == b"Makefile"
    }
}

/// Noon, so that hours before it are the same day.
fn now() -> i64 {
    time::from_local(2026, 10, 14, 12, 0, 0).unwrap()
}

fn sample() -> Listing {
    let mut builder = Builder::top();
    // Name, bytes, days since it changed, days since it was read, owner.
    for (name, size, changed, read, owner) in [
        ("report-2026.pdf", 3_000_000, 2, 400, 1),
        ("report-draft.md", 1_000, 0, 0, 1),
        ("notes.txt", 10, 40, 1, 1),
        ("IMG_0001.jpg", 500_000, 3, 3, 1),
        ("IMG_0002.png", 400_000, 3, 3, 1),
        ("photo (1).jpg", 2_000, 5, 5, 1),
        ("my-file.txt", 0, 5, 5, 1),
        ("archive.tar.gz", 5_000, 500, 5, 1),
        ("theirs.txt", 30, 5, 5, 7),
    ] {
        let ago = |days: i64| Some((now() - days * DAY) * 1_000_000_000);
        let about = About::made_up(false, size, ago(changed));
        builder.item(
            name.as_bytes(),
            &About {
                owner,
                accessed: ago(read),
                ..about
            },
        );
    }
    builder.item(
        b"Projects",
        &About::made_up(true, 0, Some(now() * 1_000_000_000)),
    );
    builder.folder(Path::new("Projects/src"), false);
    builder.item(b"main.rs", &About::made_up(false, 20, Some(0)));
    let mut listing = Listing::new(Path::new("/r"));
    listing.push(builder.finish());
    listing
}

fn parsed(query: &str) -> Filter {
    parse(query, now(), &|name| {
        if name == "ann" { vec![1] } else { vec![] }
    })
}

fn matching(query: &str, search: Search, only_names: bool) -> Vec<String> {
    let listing = sample();
    let filter = parsed(query);
    let with = With {
        root: listing.root(),
        facts: &Sample,
        search,
        only_names,
    };
    let mut scratch = Scratch::default();
    let mut found = Vec::new();
    listing.each(0..listing.end(), |_, item| {
        if let Some(score) = filter.score(&item, &with, &mut scratch) {
            found.push((-score, item.text().into_owned()));
        }
    });
    found.sort();
    if !filter.is_ranked(search) {
        found.sort_by(|a, b| a.1.cmp(&b.1));
    }
    found.into_iter().map(|(_, name)| name).collect()
}

fn found(query: &str) -> Vec<String> {
    let mut found = matching(query, Search::NameAndPath, false);
    found.sort();
    found
}

#[track_caller]
fn check(query: &str, names: &[&str]) {
    assert_eq!(found(query), names, "{query}");
}

#[test]
fn sizes_compare_in_thousands() {
    check(
        "size>450k -type:folder",
        &["IMG_0001.jpg", "report-2026.pdf"],
    );
    check(
        "size<1k -type:folder",
        &["main.rs", "my-file.txt", "notes.txt", "theirs.txt"],
    );
    check("size<=1k ext:md", &["report-draft.md"]);
    check("size:0", &["my-file.txt"]);
    check(
        "SIZE>1.5kb size<0.1MiB",
        &["archive.tar.gz", "photo (1).jpg"],
    );
    check("size>1g", &["Projects"]);
    check("size>huge", &[]);
}

#[test]
fn dates_are_local_days_and_ages_count_back() {
    check("modified<1d", &["Projects", "report-draft.md"]);
    check("date:today", &["Projects", "report-draft.md"]);
    check("mod:yesterday", &[]);
    check("modified>1y", &["archive.tar.gz", "main.rs"]);
    check("accessed>1y", &["report-2026.pdf"]);
    check("modified:2026-10-12", &["report-2026.pdf"]);
    check("modified<2026", &["archive.tar.gz", "main.rs"]);
    check("modified:2026-09", &["notes.txt"]);
    check("modified>=2026-10-14", &["Projects", "report-draft.md"]);
    check(
        "modified>2026-10-13 modified<=2026-10-14",
        &["Projects", "report-draft.md"],
    );
    check("modified:2026-13", &[]);
    check("created:today", &[]);
}

#[test]
fn either_and_not() {
    for query in [
        "ext:pdf | ext:md",
        "ext:pdf OR ext:md",
        "ext:pdf,md",
        "ext:pdf|ext:md",
    ] {
        check(query, &["report-2026.pdf", "report-draft.md"]);
    }
    for query in ["report -draft", "report !draft", "report NOT draft"] {
        check(query, &["report-2026.pdf"]);
    }
    // In small letters it is a word like any other.
    check("report or draft", &[]);
    check("ext:md,pdf -ext:pdf", &["report-draft.md"]);
    check("my-file", &["my-file.txt"]);
    check(
        "(type:pictures | ext:pdf) size>450k",
        &["IMG_0001.jpg", "report-2026.pdf"],
    );
    check(
        "-(type:pictures | ext:pdf) size>1k -type:folder",
        &["archive.tar.gz"],
    );
    check("--ext:pdf", &["report-2026.pdf"]);
    // Without an OR, parentheses are part of a name.
    check("photo (1)", &["photo (1).jpg"]);
    // Half typed.
    check("ext:pdf |", &["report-2026.pdf"]);
    check("ext:pdf ) (", &[]);
    assert_eq!(found("-").len(), 3);
}

#[test]
fn kinds_types_and_endings() {
    check(
        "type:pictures",
        &["IMG_0001.jpg", "IMG_0002.png", "photo (1).jpg"],
    );
    check("kind:pdfs,archives", &["archive.tar.gz", "report-2026.pdf"]);
    check("type:folder", &["Projects"]);
    check("type:png", &["IMG_0002.png"]);
    assert_eq!(found("type:files").len(), 10);
    check("ext:.GZ", &["archive.tar.gz"]);
    check(
        "ext:tar.gz,jpg",
        &["IMG_0001.jpg", "archive.tar.gz", "photo (1).jpg"],
    );
}

#[test]
fn patterns_and_phrases() {
    check(r"/^img_\d+\.(jpg|png)$/", &["IMG_0001.jpg", "IMG_0002.png"]);
    check(
        "re:^report|notes",
        &["notes.txt", "report-2026.pdf", "report-draft.md"],
    );
    check("/repo?rt-2.*pdf/", &["report-2026.pdf"]);
    check("/(?-i)^img/", &[]);
    check("*.jpg", &["IMG_0001.jpg", "photo (1).jpg"]);
    check("*0?0*2*", &["IMG_0002.png"]);
    check("name:img_*", &["IMG_0001.jpg", "IMG_0002.png"]);
    check(r#"name:"photo (1)""#, &["photo (1).jpg"]);
    check(r#""to (1"#, &["photo (1).jpg"]);
    check("/img_(/", &[]);
    assert_eq!(parsed("/img_(/ x").mistakes_at.first(), Some(&(0..7)));
    assert_eq!(parsed("/usr/lib").conditions_at, [] as [Range<usize>; 0]);
}

#[test]
fn owners_and_tags() {
    check("owner:7", &["theirs.txt"]);
    check("owner:ann ext:txt", &["my-file.txt", "notes.txt"]);
    check("owner:nobody-here", &[]);
    check("tag:work | ext:pdf", &["notes.txt", "report-2026.pdf"]);
    check("ext:txt -tag:work", &["my-file.txt", "theirs.txt"]);
}

#[test]
fn words_reach_into_the_path_and_rank_below_the_name() {
    check("ext:rs -src", &[]);
    check("src", &["main.rs"]);
    assert_eq!(matching("src", Search::Name, false), [] as [String; 0]);
    let ranked = matching("report | ext:jpg", Search::NameAndPath, false);
    assert!(ranked.iter().take(2).all(|name| name.starts_with("report")) && ranked.len() == 4);
}

#[test]
fn what_is_not_known_yet_rules_nothing_out() {
    assert_eq!(
        matching("size>1g ext:rs", Search::NameAndPath, true),
        ["main.rs"]
    );
    assert_eq!(
        matching("-size>1g ext:rs", Search::NameAndPath, true),
        ["main.rs"]
    );
    assert_eq!(
        matching("report -draft tag:x", Search::NameAndPath, true),
        ["report-2026.pdf"]
    );
    // Inside files, the words are looked for by someone else.
    assert_eq!(
        matching("whatever ext:rs", Search::Nothing, false),
        ["main.rs"]
    );
}

#[test]
fn the_text_is_marked_where_it_is_not_plain() {
    let filter = parsed("big size>10M  modified<7d x");
    assert_eq!(
        (filter.conditions_at, filter.words),
        (vec![4..12, 14..25], "big x".into())
    );
    let filter = parsed("report -draft | type:pdf");
    assert_eq!(filter.conditions_at, [7..8, 8..13, 14..15, 16..24]);
    assert_eq!(filter.words, "report");
    let filter = parsed(r#"todo "two words" ext:rs"#);
    assert_eq!(filter.words, "todo two words");
    assert_eq!(filter.conditions_at, [5..16, 17..23]);
    for plain in ["size>huge", "a:b", "my-file", "a ( b"] {
        let filter = parsed(plain);
        assert_eq!(filter.words, plain);
        assert_eq!(filter.conditions_at, []);
    }
}

#[test]
fn no_text_is_too_strange() {
    let deep = "(".repeat(50_000) + "a|b";
    let minus = "-".repeat(50_000) + "a";
    for query in [
        &deep,
        &minus,
        "\"",
        "|",
        "re:",
        "/",
        "//",
        "é|É -ß",
        "size>",
        "modified:0000-01-01",
        "size>99999999999999999999t",
        "modified<99999999999999d",
        "\\ /\\",
        "/a\\",
    ] {
        found(query);
    }
}
