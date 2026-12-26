use super::*;
use crate::encoding::Written;
use crate::lines::Lines;
use crate::select::{Place, Selection};
use crate::testing::{Folder, wait_for};

const TEXT: View = View::Lines(Encoding::Utf8);

fn open(folder: &Folder, bytes: &[u8], view: View) -> LargeFile {
    let path = folder.file("large", bytes);
    let file = LargeFile::open(&path, view, Wake::none()).unwrap();
    if view != View::Bytes {
        wait_for("the index", || file.lines().1.then_some(()));
    }
    file
}

fn line(file: &LargeFile, line: u64) -> String {
    file.want_lines(line..line + 1);
    wait_for("a line", || file.line(line))
}

fn matches(file: &LargeFile, query: &str) -> Vec<u64> {
    let search = file.search(query).unwrap();
    wait_for("the search", || search.is_done().then_some(()));
    search.within(0..u64::MAX)
}

/// Lines of every length: none at all, around the size of a block, and far beyond.
fn odd_lines() -> Vec<String> {
    let block = index::block_of(0) as usize;
    let lengths = [
        0,
        0,
        3,
        block - 6,
        0,
        block - 1,
        block,
        1,
        LONGEST,
        LONGEST + 1,
        3 * block,
        0,
        7,
    ];
    let lines = lengths.iter().cycle().take(100).enumerate();
    lines
        .map(|(at, &length)| at.to_string().chars().cycle().take(length).collect())
        .collect()
}

#[test]
fn every_line_is_found() {
    let folder = Folder::new();
    let lines = odd_lines();
    for text in [lines.join("\n"), lines.join("\r\n") + "\r\n"] {
        let file = open(&folder, text.as_bytes(), TEXT);
        assert_eq!(file.lines(), (100, true));
        for (at, expected) in lines.iter().enumerate() {
            let cut = expected.get(..LONGEST).unwrap_or(expected);
            assert!(line(&file, at as u64) == cut, "line {at}");
        }
        file.want_lines(100..200);
        assert_eq!(file.line(100), None);
    }
}

#[test]
fn a_view_of_lines_comes_at_once() {
    let folder = Folder::new();
    let lines: Vec<_> = (0..300_000).map(|n| format!("line {n}\n")).collect();
    let text = lines.concat();
    let file = open(&folder, text.as_bytes(), TEXT);
    assert_eq!(file.lines(), (300_000, true));
    assert!((file.progress() - 1.0).abs() < f32::EPSILON);
    for first in [0, 123_456, 299_900] {
        let view = first..first + 100;
        file.want_lines(view.clone());
        let lines: Vec<_> = wait_for("a view", || {
            view.clone()
                .map(|line| file.line(line))
                .collect::<Option<_>>()
        });
        assert!(
            lines
                .iter()
                .zip(view)
                .all(|(line, at)| *line == format!("line {at}"))
        );
    }
    let held = lock(&file.shared.blocks).held.len();
    assert!(held <= 12, "{held} blocks for three views");
}

/// However much is asked for, no more is read than is held, so that it comes to an end.
#[test]
fn asking_for_everything_stays_small() {
    let folder = Folder::new();
    let file = open(&folder, &vec![b'\n'; 8 << 20], TEXT);
    for _ in 0..3 {
        file.want_lines(0..u64::MAX);
        wait_for("the blocks", || {
            (!lock(&file.shared.blocks).is_reading).then_some(())
        });
    }
    let held = lock(&file.shared.blocks).held.len();
    assert_eq!(held, blocks::most_held(file.shared.block));
    assert_eq!(
        file.line(0).as_deref(),
        Some(""),
        "what was asked for first is among it"
    );
}

#[test]
fn other_encodings_have_lines_too() {
    let folder = Folder::new();
    let lines: Vec<_> = (0..40_000)
        .map(|n| format!("Zeile {n} \u{a0a} Größe"))
        .collect();
    for (encoding, has_mark) in [
        (Encoding::Utf16Little, true),
        (Encoding::Utf16Big, false),
        (Encoding::Utf8, true),
    ] {
        let text = Written { encoding, has_mark }
            .write(&lines.join("\r\n"))
            .unwrap();
        let file = open(&folder, &text, View::Lines(encoding));
        assert_eq!(file.lines(), (40_000, true));
        for at in [0, 1, 20_000, 39_999] {
            assert_eq!(line(&file, at), lines[at as usize]);
        }
        let expected: Vec<u64> = (0..40_000)
            .filter(|n| n.to_string().contains("999"))
            .collect();
        assert_eq!(matches(&file, "999"), expected);
        assert_eq!(matches(&file, "Größe").len(), 40_000);
        let part = Selection::new(Place::new(0, 6), Place::new(1, 7));
        assert_eq!(
            file.reader().text(&part).text,
            format!("{}\nZeile 1", lines[0].strip_prefix("Zeile ").unwrap())
        );
    }
}

#[test]
fn a_search_finds_lines_in_order() {
    let folder = Folder::new();
    let line = |n| {
        let word = if n % 100_000 == 7 {
            "Needle needle"
        } else {
            "hay"
        };
        format!("line {n} {word}\n")
    };
    let mut text = (0..300_000).map(line).collect::<Vec<_>>().concat();
    // One that lies over the seam of two pieces, in a line that goes over it with two matches.
    let seam = text.len().next_multiple_of(1 << 20);
    text.push_str("xneedle");
    text.push_str(&"x".repeat(seam - text.len() - 3));
    text.push_str("needle needle");
    let file = open(&folder, text.as_bytes(), TEXT);
    assert_eq!(matches(&file, "needle"), [7, 100_007, 200_007, 300_000]);
    assert_eq!(matches(&file, "Needle"), [7, 100_007, 200_007]);
    assert_eq!(matches(&file, "nothing"), [0; 0]);
    assert!(file.search("").is_none());

    let mut search = file.search("needle").unwrap();
    wait_for("the search", || search.is_done().then_some(()));
    assert_eq!(
        (search.current(), search.count().as_str()),
        (Some(7), "1 of 4")
    );
    search.step(false);
    assert_eq!(
        (search.current(), search.count().as_str()),
        (Some(300_000), "4 of 4")
    );
    search.step(true);
    assert_eq!(search.current(), Some(7));
    assert_eq!(search.within(8..200_008), [100_007, 200_007]);
}

#[test]
fn a_search_ends_when_it_has_enough() {
    let folder = Folder::new();
    let file = open(&folder, "a a\n".repeat(2_000_000).as_bytes(), TEXT);
    let search = file.search("a").unwrap();
    wait_for("the search", || search.is_done().then_some(()));
    assert_eq!(
        (search.len(), search.count().as_str()),
        (MOST_MATCHES, "1 of 100,000+")
    );
    assert_eq!(search.within(0..3), [0, 1, 2]);
    assert!(search.progress() < 0.9, "it goes on for nothing");
}

#[test]
fn bytes_are_shown_and_found() {
    let folder = Folder::new();
    let mut bytes = vec![0_u8; 3 << 20];
    bytes[(1 << 20) - 2..(1 << 20) + 2].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
    bytes[(3 << 20) - 5..].copy_from_slice(b"Word\n");
    let file = open(&folder, &bytes, View::Bytes);
    let at = (1 << 20) - 2;
    assert_eq!(matches(&file, "de ad be ef"), [at]);
    assert_eq!(matches(&file, "word"), [(3 << 20) - 5]);
    let view = at - 1..at + 5;
    file.want_bytes(view.clone());
    let read = wait_for("some bytes", || file.bytes(view.clone()));
    assert_eq!(hex(&read), "00 de ad be ef 00");
    let end = (3 << 20) - 5..(3 << 20) + 16;
    file.want_bytes(end.clone());
    assert_eq!(wait_for("the end", || file.bytes(end.clone())), b"Word\n");
    let reader = file.reader();
    assert_eq!(reader.bytes(end.clone(), true).text, "Word.");
    assert_eq!(reader.bytes(end, false).text, "57 6f 72 64 0a");
    assert_eq!(file.lines().0, 0);
}

#[test]
fn copying_takes_what_the_lines_have() {
    let folder = Folder::new();
    let text = odd_lines().join("\n") + "\n";
    let file = open(&folder, text.as_bytes(), TEXT);
    let lines = Lines::new(text);
    let end = Place::new(98, 5);
    for selection in [
        Selection::ALL,
        Selection::new(Place::new(2, 1), Place::new(2, 3)),
        Selection::new(Place::new(6, 65_000), Place::new(10, 70_000)),
        Selection::new(end, Place::new(3, 9)),
        Selection::new(Place::new(4, 0), Place::new(5, 0)),
        Selection::new(Place::new(2, 999), Place::new(3, 1)),
        Selection::new(Place::new(99, 0), Place::END),
        Selection::new(Place::new(100, 0), Place::END),
    ] {
        let copied = file.reader().text(&selection);
        assert!(!copied.is_cut);
        assert!(copied.text == lines.selected(&selection), "{selection:?}");
    }
}

#[test]
fn copying_ends_somewhere() {
    let folder = Folder::new();
    let line = "é".repeat(499) + "!\n";
    let file = open(
        &folder,
        line.repeat(MOST_COPIED / 1000 + 100).as_bytes(),
        TEXT,
    );
    let copied = file.reader().text(&Selection::ALL);
    assert!(copied.is_cut && copied.text.len() <= MOST_COPIED);
    assert!(copied.text.starts_with(&line) && copied.text.len() > MOST_COPIED - 1000);
}

/// A file cut short by another program is shown as far as it goes.
#[test]
fn a_file_that_shrinks_has_empty_lines() {
    let folder = Folder::new();
    let file = open(&folder, "line\n".repeat(1 << 20).as_bytes(), TEXT);
    std::fs::OpenOptions::new()
        .write(true)
        .open(folder.path().join("large"))
        .unwrap()
        .set_len(7)
        .unwrap();
    assert_eq!(
        [line(&file, 0), line(&file, 1), line(&file, 1 << 19)],
        ["line", "li", ""]
    );
    file.want_bytes(0..99);
    assert!(wait_for("bytes", || file.bytes(0..99)).len() <= 7 + 92);
    assert!(
        LargeFile::open(folder.path(), TEXT, Wake::none()).is_none(),
        "a folder"
    );
}

#[test]
fn a_file_that_is_shown_can_be_renamed_and_deleted() {
    let folder = Folder::new();
    let file = open(&folder, "a\nb\n".repeat(1000).as_bytes(), TEXT);
    let elsewhere = folder.at("elsewhere");
    std::fs::rename(folder.at("large"), &elsewhere).unwrap();
    assert_eq!(line(&file, 1), "b");
    std::fs::remove_file(&elsewhere).unwrap();
    // The name is free at once, for whoever writes the file anew.
    std::fs::write(&elsewhere, "new").unwrap();
    assert_eq!(line(&file, 1000), "a");
}
