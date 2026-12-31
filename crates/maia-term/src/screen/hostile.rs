//! What must hold for whatever a program prints, at any size of the terminal.

use maia_base::text::Needle;
use maia_testkit::{Dice, cases};

use super::read::{Place, Span};
use super::{Screen, Size};
use crate::emulator::Emulator;
use crate::link::{link_at, split_line};

/// One thing that a program may write: text, a sequence that means something, or nonsense.
fn output(dice: &mut Dice) -> Vec<u8> {
    const NUMBERS: [&str; 10] = [
        "",
        "0",
        "1",
        "2",
        "5",
        "7",
        "80",
        "9999",
        "65536",
        "99999999999999999999",
    ];
    const MODES: [&str; 12] = [
        "4", "?1", "?6", "?7", "?25", "?47", "?1000", "?1006", "?1047", "?1048", "?1049", "?2004",
    ];
    let number = |dice: &mut Dice| *dice.one_of(&NUMBERS);
    match dice.below(12) {
        0 | 1 => dice.text(30).into_bytes(),
        2 => "漢字é👩\u{200d}🏽\u{301}"
            .repeat(1 + dice.below(9))
            .into_bytes(),
        3 => dice
            .one_of(&["\r", "\n", "\r\n", "\t", "\x08", "\x0b", "\x0e", "\x0f"])
            .repeat(3)
            .into(),
        4 | 5 => {
            let numbers = dice.several(4, number).join(dice.one_of(&[";", ":"]));
            let end = *dice.one_of(b"@ABCDEFGHIJKLMPSTXZ`abcdefghlmnrstu");
            format!("\x1b[{numbers}{}", char::from(end)).into_bytes()
        }
        6 => {
            let end = *dice.one_of(&["h", "l"]);
            format!("\x1b[{}{end}", dice.one_of(&MODES)).into_bytes()
        }
        7 => format!(
            "\x1b{}",
            dice.one_of(&["7", "8", "D", "E", "M", "H", "c", "(0", "(B", "=", "#8"])
        )
        .into_bytes(),
        8 => format!("\x1b[{};{}r", number(dice), number(dice)).into_bytes(),
        9 => {
            let what = *dice.one_of(&["0", "2", "7", "8;", "9;9", "133;A", "133;D", "52;c", "4;1"]);
            let end = *dice.one_of(&["\x07", "\x1b\\", ""]);
            let said = dice.one_of(&["file:///a%20b", "https://a.b/c", "", "%ff%"]);
            format!("\x1b]{what};{said}{end}").into_bytes()
        }
        10 => format!("\x1b[{}b", number(dice)).into_bytes(),
        _ => dice.bytes(12),
    }
}

/// Asks the screen everything the pane asks it.
fn is_sound(screen: &mut Screen, dice: &mut Dice) {
    let (columns, rows) = (screen.columns, screen.rows.len());
    assert!(
        screen.cursor.x < columns && screen.cursor.y < rows,
        "the cursor is on it"
    );
    assert!(
        screen.top <= screen.bottom && screen.bottom < rows,
        "the region is on it"
    );
    for row in &screen.rows {
        assert_eq!(
            row.cells().len(),
            columns,
            "every row is as wide as the screen"
        );
    }
    assert!(
        screen.scrolled <= screen.history(),
        "the view is on rows that are kept"
    );
    let view = screen.view();
    assert_eq!(
        view.lines.len(),
        rows,
        "as many rows are shown as there are"
    );
    let place = |dice: &mut Dice| Place {
        row: dice.any() % (screen.end() + 2),
        column: dice.below(columns + 3),
    };
    let (one, other) = (place(dice), place(dice));
    _ = screen.text(Span::new(one, other));
    _ = (
        screen.word(one),
        screen.line(one.row),
        screen.hyperlink(one),
    );
    _ = screen.before_cursor();
}

#[test]
fn whatever_is_printed_the_screen_is_whole() {
    cases(300, |dice| {
        let size = |dice: &mut Dice| Size {
            columns: dice.below(24) as u16,
            rows: dice.below(9) as u16,
        };
        let mut emulator = Emulator::new(size(dice));
        for _ in 0..40 {
            match dice.below(10) {
                0 => emulator.screen.resize(size(dice)),
                1 => emulator
                    .screen
                    .scroll(*dice.one_of(&[-9, -1, 1, 9, isize::MAX, isize::MIN])),
                2 => {
                    let needle = Needle::new(dice.text(2).as_bytes(), dice.once_in(2));
                    _ = needle.map(|needle| emulator.screen.find(&needle, 50));
                }
                _ => emulator.feed(&output(dice)),
            }
            is_sound(&mut emulator.screen, dice);
        }
    });
}

/// Where the output is cut on its way is chance, and must not be seen.
#[test]
fn parts_of_the_output_draw_what_all_of_it_does() {
    cases(300, |dice| {
        let size = Size {
            columns: 12,
            rows: 5,
        };
        let bytes = dice.several(25, output).concat();
        let mut whole = Emulator::new(size);
        whole.feed(&bytes);
        let mut parts = Emulator::new(size);
        let mut rest = bytes.as_slice();
        while !rest.is_empty() {
            let (part, after) = rest.split_at(1 + dice.below(rest.len().min(9)));
            parts.feed(part);
            rest = after;
        }
        let said = |emulator: &Emulator| {
            let screen = &emulator.screen;
            (
                screen.text(screen.everything()),
                screen.cursor.x,
                screen.cursor.y,
            )
        };
        assert_eq!(
            said(&parts),
            said(&whole),
            "{:?}",
            String::from_utf8_lossy(&bytes)
        );
        assert_eq!(parts.screen.title(), whole.screen.title());
    });
}

/// Making a terminal narrower and wide again loses nothing of what was printed.
#[test]
fn another_width_keeps_every_letter() {
    cases(300, |dice| {
        let mut emulator = Emulator::new(Size {
            columns: 20,
            rows: 6,
        });
        let words: Vec<_> = (0..dice.below(30))
            .map(|at| format!("{at}-{}", "abcdefghij".repeat(dice.below(5))))
            .collect();
        for word in &words {
            emulator.feed(format!("{word}\r\n").as_bytes());
        }
        for _ in 0..6 {
            emulator.screen.resize(Size {
                columns: 2 + dice.below(40) as u16,
                rows: 1 + dice.below(12) as u16,
            });
            let text = emulator.screen.text(emulator.screen.everything());
            let said: Vec<_> = text.lines().filter(|line| !line.is_empty()).collect();
            assert_eq!(said, words);
        }
    });
}

#[test]
fn a_link_is_part_of_the_line_it_is_in() {
    cases(500, |dice| {
        let sample = "see (https://a.b/c_(d)), src/a.rs:12:5: é file:///x%20y [b/c.d:7] --f=~/g.";
        let line = if dice.once_in(3) {
            dice.text(60)
        } else {
            String::from_utf8_lossy(&dice.damaged(sample.as_bytes())).into_owned()
        };
        for at in 0..line.len() + 2 {
            if let Some((range, _)) = link_at(&line, at) {
                assert!(
                    range.contains(&at) && line.get(range).is_some(),
                    "{line:?} at {at}"
                );
            }
        }
        _ = split_line(&line);
    });
}
