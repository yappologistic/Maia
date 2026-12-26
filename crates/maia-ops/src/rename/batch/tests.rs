use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use maia_base::names::Unfit;

use super::*;
use crate::music::Tag;
use crate::rename::Case;

fn batch(names: &[&str]) -> Batch {
    let folder = |name: &str| name.starts_with("Old");
    Batch::new(
        names
            .iter()
            .map(|name| (Path::new("/x").join(name), folder(name))),
    )
}

fn made(names: &[&str], change: impl Fn(&mut Rules)) -> Vec<String> {
    let mut batch = batch(names);
    let mut rules = Rules::default();
    change(&mut rules);
    batch.set_rules(rules, &|_| false);
    let name = |row: &Row| row.name.to_string_lossy().into_owned();
    batch.rows().iter().map(name).collect()
}

const ITEMS: [&str; 5] = [
    "IMG_2041.JPG",
    "IMG_2042.jpg",
    "beach day.png",
    "Old v1.2",
    ".hidden",
];

#[test]
fn names_are_made_by_the_rules() {
    assert_eq!(
        made(&ITEMS, |_| {}),
        ITEMS,
        "nothing asked, nothing changes"
    );
    let numbered = made(&ITEMS, |rules| rules.name = "Trip ###".into());
    let expected = [
        "Trip 001.JPG",
        "Trip 002.jpg",
        "Trip 003.png",
        "Trip 004",
        "Trip 005",
    ];
    assert_eq!(numbered, expected);
    let from = made(&ITEMS, |rules| {
        rules.name = "{name} #".into();
        rules.start = " 9 ".into();
    });
    let expected = [
        "IMG_2041 9.JPG",
        "IMG_2042 10.jpg",
        "beach day 11.png",
        "Old v1.2 12",
        ".hidden 13",
    ];
    assert_eq!(from, expected);
    let last = made(&ITEMS, |rules| {
        rules.name = "#".into();
        rules.start = u64::MAX.to_string();
    });
    assert_eq!(
        last[1],
        format!("{}.jpg", u64::MAX),
        "there is no higher number"
    );
}

#[test]
fn words_are_replaced_as_text_or_by_an_expression() {
    let find = |find: &str, replace: &str, expression: bool, match_case: bool| {
        made(&ITEMS, |rules| {
            rules.find = find.into();
            rules.replace = replace.into();
            rules.expression = expression;
            rules.match_case = match_case;
        })
    };
    assert_eq!(
        find("img_", "Photo ", false, false)[..2],
        ["Photo 2041.JPG", "Photo 2042.jpg"]
    );
    assert_eq!(find("img_", "Photo ", false, true), ITEMS);
    let grouped = find(r"IMG_(\d+)", "$1 from the camera", true, false);
    assert_eq!(grouped[0], "2041 from the camera.JPG");
    assert_eq!(
        find("$", "$1", false, false),
        ITEMS,
        "a plain $ is just a $"
    );
    assert_eq!(find("img", "$1", false, false)[0], "$1_2041.JPG");
    assert_eq!(
        find("(", "", false, false),
        ITEMS,
        "as text it is just a bracket"
    );
    let mut broken = batch(&ITEMS);
    let rules = Rules {
        name: "x".into(),
        find: "(".into(),
        expression: true,
        ..Rules::default()
    };
    broken.set_rules(rules, &|_| false);
    let (status, wrong) = broken.status();
    assert!(
        wrong && status.starts_with("The expression won't work: "),
        "{status}"
    );
    assert!(status.len() > 30 && broken.plan().is_empty(), "{status}");
}

#[test]
fn letters_change_but_not_those_of_the_extension() {
    let case = |case| made(&ITEMS, |rules| rules.case = Some(case));
    assert_eq!(
        case(Case::Title)[..3],
        ["Img_2041.JPG", "Img_2042.jpg", "Beach Day.png"]
    );
    assert_eq!(case(Case::Upper)[2], "BEACH DAY.png");
}

#[test]
fn music_tags_fill_the_words_that_stand_for_them() {
    let tags = |title: &str, artist: &str, track: &str| {
        let mut tags = Tags::default();
        tags.set(Tag::Title, title);
        tags.set(Tag::Artist, artist);
        tags.set(Tag::Track, track);
        Some(tags)
    };
    let mut batch = batch(&["a.mp3", "b.flac", "c.mp3"]);
    let rules = Rules {
        name: "{track} {artist} - {title}".into(),
        ..Rules::default()
    };
    batch.set_rules(rules, &|_| false);
    assert!(
        batch.wants_tags() && batch.plan().is_empty(),
        "not before they are read"
    );
    assert_eq!(batch.status().0, "Reading the music tags…");
    let read = vec![
        tags("Intro", "Band", "1/9"),
        tags("AC/DC #1 {name}", "Them", "10"),
        None,
    ];
    batch.set_tags(read, &|_| false);
    let names: Vec<&OsStr> = batch.rows().iter().map(|row| &*row.name).collect();
    let expected = [
        "01 Band - Intro.mp3",
        "10 Them - AC-DC #1 {name}.flac",
        "-.mp3",
    ];
    assert_eq!(names, expected, "what is in a tag stands for nothing");
    assert_eq!(batch.status().0, "3 to rename");
}

#[test]
fn names_that_clash_are_not_used() {
    let taken = |path: &Path| ["/x/taken.txt", "/x/a.txt"].map(Path::new).contains(&path);
    let status = |names: &[&str], find: &str, with: &str| {
        let mut batch = batch(names);
        let rules = Rules {
            find: find.into(),
            replace: with.into(),
            expression: true,
            ..Rules::default()
        };
        batch.set_rules(rules, &taken);
        let problems: Vec<_> = batch.rows().iter().map(|row| row.problem).collect();
        (problems, batch.status().0, batch.plan().len())
    };
    let (problems, said, plan) = status(&["a.txt", "b.txt", "c.txt"], "a|b", "x");
    assert_eq!(problems, [Some(Problem::Twin), Some(Problem::Twin), None]);
    assert_eq!((&*said, plan), ("2 names can't be used", 0));
    let (problems, said, _) = status(&["b.txt"], "b", "taken");
    assert_eq!(
        (problems[0], &*said),
        (Some(Problem::Taken), "1 name can't be used")
    );
    assert_eq!(status(&["Old a"], ".*", "").0, [Some(Problem::Empty)]);
    assert_eq!(
        status(&["b.txt"], "b", "f/g").0,
        [Some(Problem::Unfit(Unfit::Letter('/')))]
    );
    assert_eq!(status(&["b.txt"], "z", "").1, "Nothing changes yet");
    // One keeps the name another one wants.
    assert_eq!(
        status(&["a.txt", "b.txt"], "b", "a").0,
        [Some(Problem::Twin); 2]
    );
}

#[test]
fn what_tells_names_apart_lies_between_what_is_alike() {
    let alike = |names: &[&str]| batch(names).alike();
    assert_eq!(
        alike(&["Trip 01.jpg", "Trip 02.jpg", "Trip 13.jpg"]),
        Some((5, 4))
    );
    assert_eq!(
        alike(&["aa", "aaa"]),
        Some((2, 0)),
        "no letter counts twice"
    );
    assert_eq!((alike(&["one"]), alike(&[])), (None, None));
}

#[test]
fn bytes_that_are_no_text_stay() {
    let path = Path::new("/x").join(OsStr::from_bytes(b"caf\xe9 a.txt"));
    let mut batch = Batch::new([(path, false)]);
    let rules = Rules {
        name: "{name} #".into(),
        ..Rules::default()
    };
    batch.set_rules(rules, &|_| false);
    assert_eq!(batch.plan()[0].1.as_bytes(), b"caf\xe9 a 1.txt");
}
