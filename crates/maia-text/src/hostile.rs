//! What must hold for every text, whoever made it. A panic on any thread ends the whole window, so
//! nothing a file says may lead to one, and nothing may take for ever.

use std::sync::mpsc;
use std::time::Duration;

use maia_testkit::{Dice, cases};

use crate::diff::Diff;
use crate::encoding::{Decoder, Encoding, Written};
use crate::environment::Environment;
use crate::lines::{Lines, real_byte, shown};
use crate::markdown::Page;
use crate::select::{Place, Selection};
use crate::table::Table;
use crate::tree::{Format, Step, Tree};
use crate::wrap::{Rows, breaks};

const DATA: [(Format, &str); 4] = [
    (
        Format::Json,
        "{\"a\": [1, -2.5e+3, true, null, \"x\\u00e9\\ud83d\\ude00\\n\"], // why\n \"b c\": {\"d\": {}, \"é\": []},}",
    ),
    (
        Format::JsonLines,
        "{\"a\": 1}\n[1, 2, {\"b\": \"ü\"}]\n\n\"text\"\n{\"last\": [",
    ),
    (
        Format::Toml,
        "a = 1\n[b.\"c d\"]\ne = [1, 2.5, 'x', \"\"\"\nmany\\\n  lines\"\"\"]\nf = {g = 1979-05-27T07:32:00Z}\n[[h]]\ni = 0xff\n[[h]]\nj.k = '''é'''\n",
    ),
    (
        Format::Yaml,
        "a: &one [1, ~, {b: c}]\nd: *one\n? [x, y]\n: |\n  many\n  lines\ne: >-\n  ü\n  z\n---\n- 'it''s'\n- \"\\x41\\n\"\n- !!str 12\n...\n",
    ),
];

const MARKDOWN: &str = "---\ntitle: x\n---\n# One *two* `three`\n\n- [ ] a\n  - b\n\n| a | b |\n|---|:-:|\n| 1 | <b>é</b> |\n\n<details><summary>more</summary>\n\n![p](a.png \"t\") [l](#one-two-three)\n\n</details>\n\n```rust\nfn a() {}\n```\n\n[^1]: note\n\n<img src=\"b.png\" width=20>\n&amp; &#x1F600; <!-- c -->\n";

const DIFF: &str = "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -1,3 +1,4 @@ fn a\n same\n-old é\n+new\r\n+more\n\\ No newline at end of file\n@@ -10 +11 @@\n-a\n+b\n";

/// A text that is like `sample`, or like nothing.
fn like(dice: &mut Dice, sample: &str) -> String {
    match dice.below(8) {
        0 => dice.text(200),
        1 => String::from_utf8_lossy(&dice.bytes(200)).into_owned(),
        _ => String::from_utf8_lossy(&dice.damaged(sample.as_bytes())).into_owned(),
    }
}

/// Runs `work` as Maia does, on a thread with the stack of a worker, and fails when it is not done
/// in `most` seconds.
fn within<T: Send + 'static>(
    most: u64,
    what: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (done, waits) = mpsc::channel();
    maia_base::work::start("hostile text", move || _ = done.send(work())).unwrap();
    waits
        .recv_timeout(Duration::from_secs(most))
        .unwrap_or_else(|why| panic!("{what}: {why}"))
}

/// Asks a tree everything the window asks it.
fn go_through(tree: &mut Tree, dice: &mut Dice) {
    let mut at = 0;
    for _ in 0..30 {
        let step = *dice.one_of(&[
            Step::Up,
            Step::Down,
            Step::PageUp,
            Step::PageDown,
            Step::First,
            Step::Last,
            Step::Out,
            Step::In,
        ]);
        at = tree.step(at, step);
        if tree.rows().is_empty() {
            return;
        }
        assert!(
            tree.row_of(at).is_some(),
            "{step:?} led to {at}, which is not shown"
        );
        let row = tree.row(at);
        let whole: String = row
            .parts
            .iter()
            .map(|(bytes, _)| row.text.get(bytes.clone()).expect("whole letters"))
            .collect();
        assert_eq!(whole, row.text, "the parts of a row are all of it");
        _ = (tree.path(at), tree.text_of(at), row.value().map(str::len));
    }
    let any = |dice: &mut Dice| Place::new(dice.below(20), dice.below(20));
    _ = tree.selected(&Selection::new(any(dice), any(dice)));
}

#[test]
fn no_data_brings_a_tree_down() {
    cases(500, |dice| {
        let (format, sample) = *dice.one_of(&DATA);
        let text = like(dice, sample);
        if let Ok(mut tree) = format.read(&text) {
            go_through(&mut tree, dice);
        }
    });
    for (format, sample) in DATA {
        assert!(
            format.read(sample).is_ok(),
            "{format:?}: the sample is right"
        );
    }
}

#[test]
fn no_nesting_is_too_deep() {
    let deep = 200_000;
    for (format, open) in [
        (Format::Json, "["),
        (Format::Json, "{\"a\":"),
        (Format::JsonLines, "["),
        (Format::Toml, "a.b."),
        (Format::Toml, "a = [["),
        (Format::Toml, "a = {b = {c = "),
        (Format::Yaml, "["),
        (Format::Yaml, "{a: "),
        (Format::Yaml, "- "),
        (Format::Yaml, "? "),
        (Format::Yaml, "a: &a\n "),
    ] {
        let text = open.repeat(deep);
        within(20, open, move || drop(format.read(&text)));
    }
    for open in [
        "> ",
        "- ",
        "* ",
        "[",
        "![",
        "<b>",
        "<details>",
        "**a ",
        "`",
        "(",
        "|",
        "_",
        "\\",
        "&",
        "<",
        "<!--",
        "# ",
        "[^",
        "[a](",
        "~~~\n",
    ] {
        let text = open.repeat(deep / 4);
        within(20, open, move || drop(Page::read(&text, None)));
    }
}

#[test]
fn no_table_is_wrong_about_its_size() {
    let sample = "name;size;\"a \"\"b\"\"\"\r\nx;1,5;\"two\nlines\"\ry;-2;é\n\n;;;\nlast;\"open";
    cases(500, |dice| {
        let text = like(dice, sample);
        let table = Table::read(text, dice.one_of(&["a.csv", "a.tsv"]), dice.once_in(2));
        assert_eq!(table.widths().len(), table.columns());
        for row in 0..=table.rows() {
            for column in 0..=table.columns() {
                _ = (table.cell(row, column), table.heading(column));
            }
        }
        if let Some(all) = table.all() {
            _ = table.selected(&all);
        }
    });
}

#[test]
fn no_document_or_diff_brings_the_preview_down() {
    cases(500, |dice| {
        let page = Page::read(&like(dice, MARKDOWN), None);
        for anchor in ["one-two-three", "", "#"] {
            if let Some(at) = page.place_of(anchor) {
                assert!(page.text.is_char_boundary(at), "{anchor} is at {at}");
            }
        }
        let diff = Diff::read(&like(dice, DIFF));
        let lines = diff.text().len();
        for row in diff.sides() {
            let sides = match row {
                crate::diff::Row::Heading(at) => [Some(at), None],
                crate::diff::Row::Lines(old, new) => [old, new],
            };
            for at in sides.into_iter().flatten() {
                assert!(at < lines, "line {at} of {lines}");
                _ = (diff.kind(at), diff.numbers(at));
            }
        }
        _ = (diff.counts(), diff.note());
    });
}

#[test]
fn lines_and_their_rows_have_every_letter() {
    let sample = "KEY=va\tlue\nexport A='é\u{202e}b'\r\n# x\n漢字漢字 👩\u{200d}🏽 a\u{301}\n\n";
    cases(500, |dice| {
        let text = like(dice, sample);
        let lines = Lines::new(text);
        let width = dice.below(12);
        let rows = Rows::new(&lines, width);
        for row in 0..rows.len() {
            let (line, start, end) = rows.at(row).unwrap();
            let seen = shown(lines.line(line));
            let end = end.unwrap_or(seen.len());
            assert!(start <= end && seen.get(start..end).is_some(), "row {row}");
            assert_eq!(rows.row_of(line, start), row);
        }
        for line in lines.iter() {
            let ends: Vec<_> = breaks(line, width).take(line.len() + 1).collect();
            assert!(ends.len() <= line.len(), "rows without an end");
            for at in 0..shown(line).len() + 2 {
                assert!(line.is_char_boundary(real_byte(line, at)), "byte {at}");
            }
        }
        let secrets = Environment::new(&lines);
        for line in 0..lines.len() {
            _ = secrets.row(&lines, line);
        }
    });
}

/// A text that comes in parts says the same as one that comes whole, however it is cut.
#[test]
fn parts_of_a_text_are_the_whole_of_it() {
    cases(500, |dice| {
        let encoding = *dice.one_of(&[
            Encoding::Utf8,
            Encoding::Western,
            Encoding::Utf16Little,
            Encoding::Utf16Big,
        ]);
        let bytes = if dice.once_in(2) {
            dice.bytes(60)
        } else {
            let written = Written {
                encoding,
                has_mark: false,
            };
            let text = dice.text(40);
            written.write(&text).unwrap_or_else(|_| text.into_bytes())
        };
        let mut decoder = Decoder::new(encoding);
        let mut told = String::new();
        let mut rest = bytes.as_slice();
        while !rest.is_empty() {
            let (part, after) = rest.split_at(1 + dice.below(rest.len()));
            told.push_str(&decoder.read(part));
            rest = after;
        }
        // The last character may still be waited for.
        let whole = encoding.read(&bytes);
        assert!(
            whole.starts_with(&told),
            "{encoding:?}: {told:?} is not {whole:?}"
        );
        assert!(
            whole.len() - told.len() <= 9,
            "{encoding:?}: too much is held back"
        );
    });
}

/// What is read and written back without a change is the same file.
#[test]
fn a_file_is_written_as_it_was_read() {
    cases(500, |dice| {
        let bytes = match dice.below(3) {
            0 => dice.bytes(80),
            1 => dice.damaged("\u{feff}Grüße, 漢字\r\n".as_bytes()),
            _ => {
                let units: Vec<_> = dice.text(40).encode_utf16().collect();
                let mut file = vec![0xff, 0xfe];
                file.extend(units.into_iter().flat_map(u16::to_le_bytes));
                if dice.once_in(2) {
                    file = dice.damaged(&file);
                }
                file
            }
        };
        if let Some(written) = Written::of(&bytes)
            && let Some(text) = written.read(&bytes)
        {
            assert_eq!(
                written.write(&text).as_deref(),
                Ok(bytes.as_slice()),
                "{written:?}"
            );
        }
    });
}
